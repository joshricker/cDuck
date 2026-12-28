// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Bridge between the desktop and Core Audio. All COM objects are created,
//! polled and released on one thread, independently of the window event loop.
use crate::{
    app_audio,
    audio::Monitor,
    config::{self, DEFAULT_INPUT, Settings},
    engine::Controller,
    push_to_talk,
    trigger::Detector,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

mod diagnostics;
mod outputs;
use outputs::Outputs;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
enum Command {
    Enable { enabled: bool },
    Capture { active: bool },
    Save { settings: Settings },
    Test,
    Diagnostics { active: bool },
    ClearDiagnostics,
    Recovery { active: bool },
    RestoreVolume { token: String },
}

// Keep endpoint identifiers separate from diagnostic reports and the
// 10 Hz WebView feed. Share the device list until an endpoint changes.
struct Published {
    data: Value,
    outputs: Arc<Outputs>,
    active: usize,
    enabled: bool,
    revision: u64,
}

type Snapshot = Arc<Mutex<Published>>;

struct Request {
    command: Command,
    retain_profile: bool,
}

pub struct Worker {
    pub settings: Settings,
    pub enabled: bool,
    pub outputs: Arc<Outputs>,
    pub icons: crate::app_icons::Icons,
    dir: PathBuf,
    frame: Snapshot,
    revision: u64,
    sender: Option<mpsc::Sender<Request>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Worker {
    pub fn send(&mut self, message: &str) -> Result<(), String> {
        self.submit(serde_json::from_str(message).map_err(|e| e.to_string())?)
    }

    pub fn save(&mut self, settings: Settings) -> Result<(), String> {
        self.submit(Command::Save { settings })
    }

    fn submit(&mut self, command: Command) -> Result<(), String> {
        let mut retain_profile = false;
        if let Command::Save { settings } = &command {
            settings
                .save(&self.dir)
                .map_err(|e| format!("Unable to save settings. {e}"))?;
            // An ordinary edit can race an automatic switch before the next
            // UI frame. Only an explicit profile selection should override it.
            retain_profile = settings.active == self.settings.active
                && settings.profiles.len() == self.settings.profiles.len();
            self.settings = settings.clone();
        }
        let enable = match &command {
            Command::Enable { enabled } => Some(*enabled),
            _ => None,
        };
        self.sender
            .as_ref()
            .unwrap()
            .send(Request {
                command,
                retain_profile,
            })
            .map_err(|_| "Audio thread stopped. Restart cDuck.".to_string())?;
        self.revision = self.revision.wrapping_add(1);
        if let Some(enabled) = enable {
            self.enabled = enabled;
        }
        Ok(())
    }

    pub fn ducking(&self) -> bool {
        let view = self.frame.lock().unwrap();
        view.data["testing"] == true || view.data["ducking"] == true
    }

    // Run even when hidden. A frame published before the most recent
    // command must never roll back a hotkey press or a profile deletion.
    pub fn sync_outputs(&mut self) -> bool {
        let view = self.frame.lock().unwrap();
        if view.revision == self.revision {
            self.enabled = view.enabled;
            self.settings.active = view.active;
        }
        if Arc::ptr_eq(&view.outputs, &self.outputs) {
            return false;
        }
        self.outputs = view.outputs.clone();
        true
    }

    pub fn frame(&self) -> Value {
        let mut data = self.frame.lock().unwrap().data.clone();
        if self.handle.as_ref().is_some_and(|h| h.is_finished()) {
            data["error"] = "Audio thread stopped. Restart cDuck.".into();
            data["enabled"] = false.into();
        }
        data
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(thread) = self.handle.take() {
            let _ = thread.join();
        }
    }
}

pub fn start() -> io::Result<Worker> {
    start_in(config::state_dir()?, push_to_talk::down)
}

fn start_in(dir: PathBuf, down: impl Fn(u8) -> bool + Send + 'static) -> io::Result<Worker> {
    let settings = Settings::load(&dir).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("Check {}. {e}", dir.join("settings.json").display()),
        )
    })?;
    let playback = Playback::default();
    let (requests, icons) = crate::app_icons::start();
    let enabled = playback.enabled;
    let outputs = playback.outputs.clone();
    let frame = Arc::new(Mutex::new(Published {
        data: json!({"enabled":enabled, "sources":[], "firing":[], "recoveryCount":0}),
        active: settings.active,
        enabled,
        outputs: outputs.clone(),
        revision: 0,
    }));
    let (sender, receiver) = mpsc::channel();
    let (ready, initial) = mpsc::sync_channel(1);
    let snapshot = frame.clone();
    let path = dir.clone();
    let config = settings.clone();
    let handle = thread::Builder::new()
        .name("cDuck audio".into())
        .spawn(move || match open_controller(&path) {
            Ok(controller) => {
                if ready.send(Ok(())).is_ok() {
                    listen(
                        controller, config, playback, receiver, snapshot, down, requests,
                    );
                }
            }
            Err(e) => {
                let _ = ready.send(Err(e));
            }
        })?;
    let worker = Worker {
        settings,
        icons,
        dir,
        enabled,
        outputs,
        revision: 0,
        frame,
        sender: Some(sender),
        handle: Some(handle),
    };
    initial.recv().map_err(io::Error::other)??;
    Ok(worker)
}

fn open_controller(path: &Path) -> io::Result<Controller> {
    windows::core::init_mta().map_err(io::Error::other)?;
    Controller::new(path)
}

struct Playback {
    enabled: bool,
    outputs: Arc<Outputs>,
    capturing: bool,
    test_until: Option<Instant>,
    reduction: f32,
    diagnostics: diagnostics::Diagnostics,
    recovery: bool,
    restore_token: Option<u64>,
    restore_result: Option<Value>,
}

impl Default for Playback {
    fn default() -> Self {
        // Pause lasts for this run only, including while the window is hidden.
        Self {
            enabled: true,
            outputs: Arc::default(),
            capturing: false,
            test_until: None,
            reduction: 0.0,
            diagnostics: diagnostics::Diagnostics::default(),
            recovery: false,
            restore_token: None,
            restore_result: None,
        }
    }
}

impl Playback {
    fn push_to_talk(&self, settings: &Settings, down: impl Fn(u8) -> bool) -> bool {
        self.enabled
            && !self.capturing
            && settings
                .profile()
                .push_to_talk
                .is_some_and(|binding| binding.held(down))
    }

    fn testing(&self, now: Instant) -> bool {
        self.test_until.is_some_and(|end| now < end)
    }

    fn command(&mut self, command: Command, settings: &mut Settings, now: Instant) -> bool {
        // Return true when the old profile's volumes must be restored now.
        match command {
            Command::Diagnostics { active } => {
                self.diagnostics.visible = active;
                false
            }
            Command::ClearDiagnostics => {
                self.diagnostics.clear();
                false
            }
            Command::Recovery { active } => {
                self.recovery = active;
                self.restore_result = None;
                false
            }
            Command::RestoreVolume { token } => {
                if self.recovery {
                    self.restore_token = Some(token.parse().unwrap_or(0));
                }
                false
            }
            Command::Enable { enabled } => {
                self.enabled = enabled;
                if !enabled {
                    self.test_until = None;
                }
                !enabled
            }
            Command::Capture { active } => {
                self.capturing = active;
                false
            }
            Command::Test => {
                self.test_until = Some(now + Duration::from_secs(2));
                false
            }
            Command::Save { settings: mut next } => {
                let previous = settings.output_action(&self.outputs.default_id);
                let action = next.output_action(&self.outputs.default_id);
                // Removing a different profile renumbers references but is
                // not a request to override the user's manual pause.
                let routed = settings.profiles.len() == next.profiles.len()
                    && action != previous
                    && self.apply_rule(&mut next, action);
                let switch = next.active != settings.active
                    || next.profile().name != settings.profile().name;
                *settings = next;
                if switch {
                    self.test_until = None;
                    self.diagnostics.profile_changed();
                }
                switch || routed
            }
        }
    }
}

fn listen(
    mut control: Controller,
    mut settings: Settings,
    mut state: Playback,
    receiver: mpsc::Receiver<Request>,
    frame: Snapshot,
    down: impl Fn(u8) -> bool,
    requests: crate::app_icons::Requests,
) {
    let mut monitor = Monitor::default();
    let mut detector = Detector::default();
    let mut scan = Instant::now();
    let mut publish = scan;
    let mut revision = 0_u64;
    loop {
        let rescan = Instant::now() >= scan;
        let mut routed = false;
        if rescan {
            if let Err(e) = monitor.rescan() {
                monitor
                    .warnings
                    .push(format!("Windows audio unavailable, retrying. {e}"));
            } else {
                if monitor.warnings.is_empty() {
                    state.diagnostics.devices(&monitor);
                }
                // Resolve the rule before sampling any mic or lowering any
                // session, including on the first scan at sign-in.
                routed = state.scan_outputs(&monitor, &mut settings);
                if routed {
                    control.reset(&monitor);
                    detector = Detector::default();
                    state.reduction = 0.0;
                    publish = Instant::now();
                }
            }
            requests.scan(&monitor);
            scan = Instant::now() + Duration::from_secs(1);
        }
        let profile = settings.profile();
        monitor.sample(profile, state.enabled);
        let now = Instant::now();
        detector.tick(profile, &monitor, now);
        let testing = state.testing(now);
        let held = state.push_to_talk(&settings, &down);
        if state.enabled || testing || state.reduction > 0.0 {
            // After a manual test, finish the normal hold and release even if
            // the master switch is off. Ignore real triggers in that case.
            let signals = if state.enabled {
                detector.firing.as_slice()
            } else {
                &[]
            };
            state.reduction = control.tick(profile, &monitor, signals, now, testing || held);
        } else if rescan && !routed {
            control.reset(&monitor);
        }
        // Track transitions at the audio cadence, even during a tray-only
        // session. Build the detailed view only while it is requested.
        state.diagnostics.observe(
            profile,
            &detector,
            control.phase(state.reduction, now),
            state.enabled,
            testing,
            held,
        );
        if now >= publish {
            let mut warnings = monitor.warnings.clone();
            warnings.extend(control.warning());
            for device in &monitor.playback {
                if let Err(e) = &device.sessions {
                    warnings.push(format!("{} unavailable. {e}", device.name));
                }
            }
            let sources = sources(&monitor);
            let mut data = json!({
                "enabled":state.enabled, "testing":testing, "ducking":state.reduction > 0.0,
                "pushToTalkHeld":held,
                "reduction":state.reduction * 100.0, "error":warnings.join(" "),
                "sources":sources, "firing":detector.firing,
                "recoveryCount":control.recovery_count(),
            });
            if state.recovery {
                let entries = control.recovery(&monitor);
                data["recovery"] = json!({
                    "unavailable": entries.is_none(),
                    "entries": entries.unwrap_or_default(),
                    "result": state.restore_result,
                });
            }
            if state.diagnostics.visible {
                data["diagnostics"] = state.diagnostics.snapshot(
                    profile,
                    &detector,
                    &monitor,
                    &sources,
                    &control.original_levels(),
                );
            }
            *frame.lock().unwrap() = Published {
                data,
                outputs: state.outputs.clone(),
                active: settings.active,
                enabled: state.enabled,
                revision,
            };
            monitor.reset_peaks();
            publish = now + Duration::from_millis(100);
        }
        match receiver.recv_timeout(Duration::from_millis(10)) {
            Ok(Request {
                mut command,
                retain_profile,
            }) => {
                revision = revision.wrapping_add(1);
                if retain_profile && let Command::Save { settings: next } = &mut command {
                    next.active = settings.active;
                }
                if let Command::Save { settings: next } = &command
                    && (settings.profile().triggers != next.profile().triggers
                        || settings.profile().confirm_ms != next.profile().confirm_ms)
                {
                    detector = Detector::default();
                }
                publish = Instant::now();
                if state.command(command, &mut settings, publish) {
                    control.reset(&monitor);
                    detector = Detector::default();
                    state.reduction = 0.0;
                }
                if let Some(token) = state.restore_token.take() {
                    let result = control.restore_volume(token, &monitor);
                    state.restore_result = Some(json!({
                        "token": token.to_string(), "ok": result.is_ok(),
                        "message": result.err().unwrap_or("Original volume restored."),
                    }));
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    control.reset(&monitor);
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Source {
    id: String,
    name: String,
    kind: &'static str,
    count: usize,
    active: bool,
    peak_db: Option<f32>,
    volume: Option<f32>,
    muted: bool,
    input_status: Option<&'static str>,
    input_error: Option<String>,
    app_status: Option<&'static str>,
    app_error: Option<String>,
}

impl Source {
    fn add_app_status(&mut self, status: app_audio::Status) {
        // Use all working processes, but keep a visible warning for any
        // failed one. Session discovery order must not change the result.
        if self.app_status.is_none()
            || status == app_audio::Status::Live
            || (self.app_status != Some("live") && matches!(status, app_audio::Status::Error(_)))
        {
            self.app_status = Some(status.name());
        }
        if self.app_error.is_none() {
            self.app_error = status.error();
        }
    }

    fn add(&mut self, peak: Option<f32>, volume: Option<f32>, active: bool) {
        self.count += 1;
        if let Some(peak) = peak {
            let db = 20.0 * peak.max(0.0001).log10();
            self.peak_db = Some(self.peak_db.unwrap_or(-80.0).max(db));
        }
        // Windows can retain an idle session after leaving a call. Prefer
        // the sliders on live sessions, independent of enumeration order.
        if active && !self.active {
            self.volume = None;
            self.active = true;
        }
        if let Some(volume) = volume
            && self.active == active
        {
            self.volume = Some(self.volume.unwrap_or(0.0).max(volume * 100.0));
        }
    }
}

fn sources(monitor: &Monitor) -> Vec<Source> {
    let mut groups = BTreeMap::new();
    for meter in monitor.sources() {
        let muted = meter.id.starts_with("input:") && meter.muted();
        let (input_status, error) = meter.direct_status();
        let mut add = |id: &str| {
            let source = groups.entry(id.to_owned()).or_insert_with(|| Source {
                id: id.to_owned(),
                name: meter.name.clone(),
                kind: if id.starts_with("input:") {
                    "input"
                } else {
                    "app"
                },
                muted,
                input_status,
                input_error: error.map(str::to_owned),
                ..Source::default()
            });
            if let Some(status) = meter.app_status {
                source.add_app_status(status);
            }
            source.add(meter.peak, meter.volume(), meter.active());
        };
        add(&meter.id);
        if meter.id == monitor.default_input {
            add(DEFAULT_INPUT);
        }
    }
    groups.into_values().collect()
}

#[cfg(test)]
mod reconnect;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_listening_and_pause_only_lasts_until_restart() {
        let now = Instant::now();
        let mut settings = Settings::default();
        let mut state = Playback::default();
        assert!(state.enabled);
        assert!(!state.testing(now));
        assert_eq!(state.reduction, 0.0);
        assert!(state.command(Command::Enable { enabled: false }, &mut settings, now));
        let saved = settings.clone();
        state.command(Command::Save { settings: saved }, &mut settings, now);
        assert!(!state.enabled);
        assert!(Playback::default().enabled);
    }

    #[test]
    fn only_watch_the_bound_key_while_enabled_and_outside_the_picker() {
        let now = Instant::now();
        let mut settings = Settings::default();
        let mut state = Playback::default();
        let unpolled = |_| panic!("Unexpected key query");
        assert!(!state.push_to_talk(&settings, unpolled));
        settings.profiles[0].push_to_talk = Some(push_to_talk::Binding {
            key: 5,
            ctrl: false,
            shift: false,
            alt: false,
        });
        assert!(state.push_to_talk(&settings, |key| key == 5));
        state.command(Command::Capture { active: true }, &mut settings, now);
        assert!(!state.push_to_talk(&settings, unpolled));
        state.command(Command::Capture { active: false }, &mut settings, now);
        assert!(state.push_to_talk(&settings, |key| key == 5));
        assert!(state.command(Command::Enable { enabled: false }, &mut settings, now));
        assert!(!state.push_to_talk(&settings, unpolled));
    }

    #[test]
    fn meter_combines_sessions_without_hiding_an_unavailable_reading() {
        let mut source = Source {
            id: "app:discord.exe".into(),
            name: "Discord.exe".into(),
            kind: "app",
            ..Source::default()
        };
        source.add(None, None, false);
        assert_eq!(source.peak_db, None);
        source.add(Some(0.0), Some(0.8), false);
        assert_eq!(source.peak_db, Some(-80.0));
        source.add(Some(0.1), Some(0.75), true);
        source.add(Some(0.01), Some(1.0), false);
        let json = serde_json::to_value(source).unwrap();
        assert_eq!(json["count"], 4);
        assert_eq!(json["peakDb"], -20.0);
        assert_eq!(json["volume"], 75.0);
    }

    #[test]
    fn one_failed_discord_process_does_not_hide_another_live_one() {
        use app_audio::Status::{Error, Live, Starting};
        let failed = Error(windows::Win32::Foundation::E_FAIL);
        for states in [[failed, Live, Starting], [Live, Starting, failed]] {
            let mut source = Source::default();
            for state in states {
                source.add_app_status(state);
            }
            let frame = serde_json::to_value(source).unwrap();
            assert_eq!(frame["appStatus"], "live");
            assert!(frame["appError"].as_str().unwrap().contains("0x80004005"));
        }
    }

    #[test]
    fn test_expires_and_pause_cancels_it_immediately() {
        let mut state = Playback::default();
        let mut settings = Settings::default();
        let now = Instant::now();
        state.command(Command::Enable { enabled: false }, &mut settings, now);
        assert!(!state.command(Command::Test, &mut settings, now));
        assert!(state.testing(now));
        assert!(!state.enabled);
        assert!(!state.testing(now + Duration::from_secs(2)));
        assert!(state.command(Command::Enable { enabled: false }, &mut settings, now));
        assert!(!state.testing(now));
    }

    #[test]
    fn switching_profiles_stops_a_test_before_it_can_duck_new_targets() {
        let mut state = Playback::default();
        let mut settings = Settings::default();
        let now = Instant::now();
        state.command(Command::Test, &mut settings, now);
        let mut next = settings.clone();
        next.profiles.push(next.profile().clone());
        next.active = 1;
        let command = serde_json::from_value(json!({"type":"save", "settings":next})).unwrap();
        assert!(state.command(command, &mut settings, now));
        assert!(!state.testing(now));
        assert_eq!(settings.active, 1);
    }

    #[test]
    #[ignore = "requires the Windows cDuck controller to be free"]
    fn worker_recovery_window_checks_only_a_fake_offline_record() {
        use crate::config::Mode;
        use std::{fs, time::SystemTime};

        fn wait(worker: &Worker, ready: impl Fn(&Value) -> bool) -> Value {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let frame = worker.frame();
                if ready(&frame) {
                    return frame;
                }
                assert!(Instant::now() < deadline, "Timed out waiting for recovery");
                thread::sleep(Duration::from_millis(10));
            }
        }

        // No microphone, keyboard polling, or real Windows mixer targets.
        let guid = windows::core::GUID::new().unwrap();
        let dir = std::env::temp_dir().join(format!("cduck-recovery-{guid:?}"));
        let mut settings = Settings::default();
        settings.profiles[0].triggers.clear();
        settings.profiles[0].targets.clear();
        settings.profiles[0].mode = Mode::Selected;
        settings.save(&dir).unwrap();
        let path = dir.join("volumes.json");
        let timestamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let record = json!({"private-session-id": {
            "group": "", "baseline": 0.65, "last": 0.13, "timestamp": timestamp, "name": "Game.exe"
        }});
        fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
        let mut worker = start_in(dir.clone(), |_| false).unwrap();
        let hidden = wait(&worker, |frame| frame["recoveryCount"] == 1);
        assert!(hidden.get("recovery").is_none());
        assert!(!worker.ducking());
        worker.send(r#"{"type":"recovery","active":true}"#).unwrap();
        let open = wait(&worker, |frame| frame["recovery"].is_object());
        let row = &open["recovery"]["entries"][0];
        assert_eq!(row["name"], "Game.exe");
        assert_eq!(row["status"], "offline");
        assert!(row["current"].is_null());
        assert!(!row.to_string().contains("private-session-id"));
        worker
            .send(&json!({"type":"restoreVolume","token":row["token"]}).to_string())
            .unwrap();
        let refused = wait(&worker, |frame| frame["recovery"]["result"]["ok"] == false);
        assert_eq!(refused["recovery"]["result"]["token"], row["token"]);
        assert_eq!(refused["recoveryCount"], 1);
        worker
            .send(r#"{"type":"recovery","active":false}"#)
            .unwrap();
        wait(&worker, |frame| frame.get("recovery").is_none());
        worker.send(r#"{"type":"test"}"#).unwrap();
        wait(&worker, |frame| frame["testing"] == true);
        assert!(worker.ducking());
        drop(worker);
        fs::remove_file(path).unwrap();
        fs::remove_file(dir.join("settings.json")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
