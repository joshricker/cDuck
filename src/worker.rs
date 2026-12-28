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

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
enum Command {
    Enable { enabled: bool },
    Capture { active: bool },
    Save { settings: Settings },
    Test,
    Diagnostics { active: bool },
    ClearDiagnostics,
}

type Snapshot = Arc<Mutex<Value>>;

pub struct Worker {
    pub settings: Settings,
    pub enabled: bool,
    dir: PathBuf,
    frame: Snapshot,
    sender: Option<mpsc::Sender<Command>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Worker {
    pub fn send(&mut self, message: &str) -> Result<(), String> {
        let command: Command = serde_json::from_str(message).map_err(|e| e.to_string())?;
        if let Command::Save { settings } = &command {
            settings
                .save(&self.dir)
                .map_err(|e| format!("Unable to save settings. {e}"))?;
            self.settings = settings.clone();
        }
        let enable = match &command {
            Command::Enable { enabled } => Some(*enabled),
            _ => None,
        };
        self.sender
            .as_ref()
            .unwrap()
            .send(command)
            .map_err(|_| "Audio thread stopped. Restart cDuck.".to_string())?;
        if let Some(enabled) = enable {
            self.enabled = enabled;
        }
        Ok(())
    }

    pub fn frame(&self) -> Value {
        let mut data = self.frame.lock().unwrap().clone();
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
    let enabled = playback.enabled;
    let frame = Arc::new(Mutex::new(
        json!({"enabled":enabled, "sources":[], "firing":[]}),
    ));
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
                    listen(controller, config, playback, receiver, snapshot, down);
                }
            }
            Err(e) => {
                let _ = ready.send(Err(e));
            }
        })?;
    let worker = Worker {
        settings,
        dir,
        enabled,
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
    capturing: bool,
    test_until: Option<Instant>,
    reduction: f32,
    diagnostics: diagnostics::Diagnostics,
}

impl Default for Playback {
    fn default() -> Self {
        // Pause lasts for this run only, including while the window is hidden.
        Self {
            enabled: true,
            capturing: false,
            test_until: None,
            reduction: 0.0,
            diagnostics: diagnostics::Diagnostics::default(),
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
            Command::Save { settings: next } => {
                let switch = next.active != settings.active
                    || next.profile().name != settings.profile().name;
                *settings = next;
                if switch {
                    self.test_until = None;
                    self.diagnostics.profile_changed();
                }
                switch
            }
        }
    }
}

fn listen(
    mut control: Controller,
    mut settings: Settings,
    mut state: Playback,
    receiver: mpsc::Receiver<Command>,
    frame: Snapshot,
    down: impl Fn(u8) -> bool,
) {
    let mut monitor = Monitor::default();
    let mut detector = Detector::default();
    let mut scan = Instant::now();
    let mut publish = scan;
    loop {
        let rescan = Instant::now() >= scan;
        if rescan {
            if let Err(e) = monitor.rescan() {
                monitor
                    .warnings
                    .push(format!("Windows audio unavailable, retrying. {e}"));
            } else if monitor.warnings.is_empty() {
                state.diagnostics.devices(&monitor);
            }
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
        } else if rescan {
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
            });
            if state.diagnostics.visible {
                data["diagnostics"] = state.diagnostics.snapshot(
                    profile,
                    &detector,
                    &monitor,
                    &sources,
                    &control.original_levels(),
                );
            }
            *frame.lock().unwrap() = data;
            monitor.reset_peaks();
            publish = now + Duration::from_millis(100);
        }
        match receiver.recv_timeout(Duration::from_millis(10)) {
            Ok(command) => {
                if let Command::Save { settings: next } = &command
                    && (settings.profile().triggers != next.profile().triggers
                        || settings.profile().confirm_ms != next.profile().confirm_ms)
                {
                    detector = Detector::default();
                }
                publish = Instant::now();
                if state.command(command, &mut settings, publish) {
                    control.reset(&monitor);
                    state.reduction = 0.0;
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
}
