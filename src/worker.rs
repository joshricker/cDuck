// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Bridge between the desktop and Core Audio. All COM objects are created,
//! polled and released on one thread, independently of the window event loop.
use crate::{
    app_audio,
    audio::Monitor,
    config::{self, DEFAULT_INPUT, Profile, Settings},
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
    activity: (bool, String, u8),
    outputs: Arc<Outputs>,
    active: usize,
    enabled: bool,
    revision: u64,
}

type Snapshot = Arc<Mutex<Published>>;

enum Request {
    Command {
        command: Command,
        retain_profile: bool,
    },
    Visible(bool),
    Suspend(mpsc::SyncSender<()>),
    Resume,
    Stop,
}

// Keep COM calls on the worker. A blocked audio driver must never prevent
// the desktop thread from returning a Windows suspend or shutdown message.
#[derive(Clone)]
pub struct Power(mpsc::Sender<Request>);

impl Power {
    pub fn suspend(&self) {
        let (ack, done) = mpsc::sync_channel(1);
        if self.0.send(Request::Suspend(ack)).is_ok() {
            let _ = done.recv_timeout(Duration::from_millis(250));
        }
    }

    pub fn resume(&self) {
        let _ = self.0.send(Request::Resume);
    }
}

pub struct Worker {
    pub settings: Settings,
    pub enabled: bool,
    pub outputs: Arc<Outputs>,
    pub icons: crate::app_icons::Icons,
    dir: PathBuf,
    frame: Snapshot,
    revision: u64,
    visible: bool,
    sender: mpsc::Sender<Request>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Worker {
    pub fn power(&self) -> Power {
        Power(self.sender.clone())
    }

    pub fn set_visible(&mut self, visible: bool) {
        if self.visible != visible {
            self.visible = visible;
            let _ = self.sender.send(Request::Visible(visible));
        }
    }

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
                .map_err(|e| match e.kind() {
                    io::ErrorKind::InvalidData => e.to_string(),
                    _ => format!("Could not save settings. Check free space and write access to the cDuck data folder. {e}"),
                })?;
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
            .send(Request::Command {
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

    pub fn activity(&self) -> (bool, String, u8) {
        self.frame.lock().unwrap().activity.clone()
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
        if data.is_null() {
            // The first repaint can arrive before the show request is read.
            data = json!({"enabled":self.enabled, "sources":[], "firing":[], "recoveryCount":0});
        }
        if self.handle.as_ref().is_some_and(|h| h.is_finished()) {
            data["error"] = "Audio thread stopped. Restart cDuck.".into();
            data["enabled"] = false.into();
        }
        data
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // The window subclass can still hold a Power handle.
        let _ = self.sender.send(Request::Stop);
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
            format!("Could not load {}. Back up this file and check its contents and permissions. To start with defaults, rename it and reopen cDuck.\n\n{e}", dir.join("settings.json").display()),
        )
    })?;
    let playback = Playback::default();
    let (requests, icons) = crate::app_icons::start();
    let enabled = playback.enabled;
    let outputs = playback.outputs.clone();
    let frame = Arc::new(Mutex::new(Published {
        data: json!({"enabled":enabled, "sources":[], "firing":[], "recoveryCount":0}),
        activity: Default::default(),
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
        visible: true,
        sender,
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

    fn activity(
        &self,
        profile: &Profile,
        firing: &[String],
        testing: bool,
        held: bool,
        phase: &str,
    ) -> (bool, String, u8) {
        if !testing && self.reduction <= 0.0 {
            return Default::default();
        }
        let reason = if testing {
            "Preview"
        } else if held {
            "Push to talk"
        } else if let Some(trigger) = profile
            .triggers
            .iter()
            .filter(|t| self.enabled && t.enabled && firing.contains(&t.id))
            .max_by_key(|t| t.reduction.unwrap_or(profile.reduction))
        {
            let name = trigger.name.as_str();
            name.strip_suffix(".exe").unwrap_or(name)
        } else if phase == "hold" {
            "Hold"
        } else {
            "Fade back"
        };
        (
            true,
            diagnostics::label(reason),
            (self.reduction * 100.0).round() as u8,
        )
    }

    fn snapshot(
        &self,
        profile: &Profile,
        detector: &Detector,
        monitor: &Monitor,
        control: &Controller,
        testing: bool,
        held: bool,
    ) -> Value {
        let mut warnings = monitor.warnings.clone();
        warnings.extend(control.warning());
        for device in &monitor.playback {
            if let Err(e) = &device.sessions {
                warnings.push(format!(
                    "{} unavailable. Check the output connection. Retrying. {e}",
                    device.name
                ));
            }
        }
        let sources = sources(monitor);
        let mut data = json!({
            "enabled":self.enabled, "testing":testing, "ducking":self.reduction > 0.0,
            "pushToTalkHeld":held,
            "reduction":self.reduction * 100.0, "error":warnings.join(" "),
            "sources":sources, "firing":detector.firing,
            "recoveryCount":control.recovery_count(),
        });
        if self.recovery {
            let entries = control.recovery(monitor);
            data["recovery"] = json!({
                "unavailable": entries.is_none(),
                "entries": entries.unwrap_or_default(),
                "result": self.restore_result,
            });
        }
        if self.diagnostics.visible {
            data["diagnostics"] = self.diagnostics.snapshot(
                profile,
                detector,
                monitor,
                &sources,
                &control.original_levels(),
            );
        }
        data
    }

    fn disconnect(
        &mut self,
        monitor: &mut Monitor,
        detector: &mut Detector,
        control: &mut Controller,
    ) {
        self.test_until = None;
        self.reduction = 0.0;
        *detector = Detector::default();
        monitor.invalidate();
        // The empty generation releases stale mixer handles. The next live
        // scan will reconcile any original levels still in the journal.
        control.reset(monitor);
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

const SCAN_PERIOD: Duration = Duration::from_secs(1);
const AUDIO_POLL: Duration = Duration::from_millis(10);
const SLEEP_TIMEOUT: Duration = Duration::from_secs(5);

// Windows can cancel a shutdown or miss the matching resume notification.
// Also detect a long gap between polls when no power message was delivered.
fn needs_restart(now: Instant, last_wait: Instant, suspended_until: Option<Instant>) -> bool {
    now.saturating_duration_since(last_wait) >= Duration::from_secs(3)
        || suspended_until.is_some_and(|deadline| now >= deadline)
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
    let mut last_wait = scan;
    let mut suspended_until = None;
    let mut visible = true;
    let mut revision = 0_u64;
    loop {
        let now = Instant::now();
        if needs_restart(now, last_wait, suspended_until) {
            state.disconnect(&mut monitor, &mut detector, &mut control);
            suspended_until = None;
            scan = now;
            publish = now;
        }
        let awake = suspended_until.is_none();
        let rescan = awake && now >= scan;
        let mut routed = false;
        if rescan {
            if let Err(e) = monitor.rescan() {
                monitor.warnings.push(format!(
                    "Windows audio unavailable. Check the Windows Audio service. Retrying. {e}"
                ));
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
            if visible {
                requests.scan(&monitor, settings.profile());
            }
            scan = Instant::now() + SCAN_PERIOD;
        }
        let profile = settings.profile();
        let listening = monitor.sample_for_view(profile, state.enabled, visible);
        let now = Instant::now();
        detector.tick(profile, &monitor, now);
        let testing = awake && state.testing(now);
        let reducing = state.reduction > 0.0;
        let held = awake && state.push_to_talk(&settings, &down);
        if awake && (state.enabled || testing || state.reduction > 0.0) {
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
        let phase = control.phase(state.reduction, now);
        state
            .diagnostics
            .observe(profile, &detector, phase, state.enabled, testing, held);
        // Push the final release before an idle tray worker goes to sleep.
        if now >= publish || (reducing && state.reduction == 0.0) {
            let data = if visible {
                state.snapshot(profile, &detector, &monitor, &control, testing, held)
            } else {
                // A tray session only needs activity and routing updates.
                // Release any previous diagnostics/recovery frame as well.
                Value::Null
            };
            let activity = state.activity(profile, &detector.firing, testing, held, phase);
            *frame.lock().unwrap() = Published {
                data,
                activity,
                outputs: state.outputs.clone(),
                active: settings.active,
                enabled: state.enabled,
                revision,
            };
            monitor.reset_peaks();
            publish = now + Duration::from_millis(100);
        }
        // A pause or a missing trigger requires only the periodic endpoint
        // scan. Commands (including hotkeys) wake recv_timeout immediately.
        last_wait = Instant::now();
        let wait = if let Some(until) = suspended_until {
            until.saturating_duration_since(last_wait)
        } else if visible
            || listening
            || testing
            || state.reduction > 0.0
            || (state.enabled && profile.push_to_talk.is_some())
        {
            AUDIO_POLL
        } else {
            scan.saturating_duration_since(last_wait)
        };
        match receiver.recv_timeout(wait) {
            Ok(Request::Suspend(ack)) => {
                // Try a normal restoration while Windows still owns working
                // sessions, before closing capture streams and mixer handles.
                control.reset(&monitor);
                state.disconnect(&mut monitor, &mut detector, &mut control);
                publish = Instant::now();
                suspended_until = Some(publish + SLEEP_TIMEOUT);
                let _ = ack.send(());
            }
            Ok(Request::Resume) => suspended_until = Some(Instant::now()),
            Ok(Request::Visible(show)) => {
                visible = show;
                monitor.reset_peaks();
                if visible {
                    requests.scan(&monitor, settings.profile());
                }
                publish = Instant::now();
            }
            Ok(Request::Command {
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
            Ok(Request::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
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
    fn wake_and_cancelled_shutdown_reopen_audio_even_without_a_resume_message() {
        let start = Instant::now();
        assert!(!needs_restart(start + SCAN_PERIOD, start, None));
        assert!(needs_restart(start + Duration::from_secs(30), start, None));
        let fallback = start + SLEEP_TIMEOUT;
        assert!(!needs_restart(start, start, Some(fallback)));
        assert!(needs_restart(fallback, fallback, Some(fallback)));
        assert!(needs_restart(start, start, Some(start)));
    }

    #[test]
    fn tray_reports_the_trigger_preview_hold_and_release_without_a_webview() {
        let mut state = Playback::default();
        let mut settings = Settings::default();
        let p = &mut settings.profiles[0];
        let app = p.triggers[0].id.clone();
        p.triggers[1].reduction = Some(50);
        let mic = p.triggers[1].id.clone();
        assert_eq!(
            state.activity(p, &[], false, false, "listening"),
            Default::default()
        );
        state.reduction = 0.798;
        let reason = |signals: &[String], preview, held, phase| {
            state.activity(p, signals, preview, held, phase)
        };
        assert_eq!(
            reason(&[app, mic.clone()], false, false, "ducked"),
            (true, "Discord".into(), 80)
        );
        assert_eq!(
            reason(&[mic], false, false, "ducked").1,
            "Default communications mic"
        );
        assert_eq!(reason(&[], true, false, "attack").1, "Preview");
        assert_eq!(reason(&[], false, true, "ducked").1, "Push to talk");
        assert_eq!(reason(&[], false, false, "hold").1, "Hold");
        assert_eq!(reason(&[], false, false, "release").1, "Fade back");
    }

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
        assert!(!worker.activity().0);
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
        assert!(worker.activity().0);

        // Tray mode retains activity, even with a hidden recovery panel.
        // No WebView payload or source strings should be built until shown.
        worker.set_visible(false);
        wait(&worker, |_| worker.frame.lock().unwrap().data.is_null());
        assert_eq!(worker.activity().1, "Preview");
        let power = worker.power();
        power.suspend();
        wait(&worker, |_| !worker.activity().0);
        power.resume();
        worker.set_visible(true);
        wait(&worker, |f| {
            f["testing"] == false && f["recoveryCount"] == 1
        });
        // Dropping a worker is independent of the window callback's clone.
        drop(worker);
        drop(power);
        fs::remove_file(path).unwrap();
        fs::remove_file(dir.join("settings.json")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
