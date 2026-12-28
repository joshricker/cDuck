// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Read-only view of the audio worker. History contains transitions, never
//! audio samples, session identifiers, paths, key bindings or error strings.
use super::Source;
use crate::{audio::Monitor, config::Profile, engine::target_limits, trigger::Detector};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    time::{SystemTime, UNIX_EPOCH},
};

const CAPACITY: usize = 100;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    time: u64,
    kind: &'static str,
    action: &'static str,
    name: String,
    level_db: Option<f32>,
    threshold_db: Option<i32>,
    reduction: Option<u32>,
}

impl Event {
    fn new(kind: &'static str, action: &'static str, name: &str) -> Self {
        Self {
            time: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
            kind,
            action,
            name: label(name),
            level_db: None,
            threshold_db: None,
            reduction: None,
        }
    }
}

// Friendly names can also come from a manually edited profile.
pub(super) fn label(name: &str) -> String {
    if name.starts_with("input:") || name.starts_with("output:") {
        return "Audio device".into();
    }
    // A slash is common in device labels such as "Headset / Speakers".
    let name = if name.contains('\\') || name.starts_with('/') || name.contains(":/") {
        name.rsplit(['/', '\\']).next().unwrap_or_default()
    } else {
        name
    };
    name.chars()
        .filter(|ch| !ch.is_control())
        .take(160)
        .collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Device {
    #[serde(skip)]
    key: String,
    name: String,
    kind: &'static str,
    is_default: bool,
}

impl Device {
    fn new(id: &str, name: &str, kind: &'static str, default: &str) -> Self {
        Self {
            key: if id.is_empty() {
                format!("{kind}:{name}")
            } else {
                id.to_owned()
            },
            name: label(name),
            kind,
            is_default: !id.is_empty() && id == default,
        }
    }
}

#[derive(Default)]
pub(super) struct Diagnostics {
    pub(super) visible: bool,
    devices: Option<Vec<Device>>,
    events: VecDeque<Event>,
    // Compare active selections rather than taking a new copy every tick.
    firing: Vec<(String, String)>,
    phase: Option<&'static str>,
    paused: bool,
    preview: bool,
    held: bool,
}

impl Diagnostics {
    fn push(&mut self, event: Event) {
        if self.events.len() == CAPACITY {
            self.events.pop_back();
        }
        self.events.push_front(event);
    }

    pub(super) fn clear(&mut self) {
        // Keep current state, so clearing does not immediately replay it.
        self.events.clear();
    }

    pub(super) fn profile_changed(&mut self) {
        self.firing.clear();
        self.phase = None;
        self.push(Event::new("control", "Profile changed", ""));
    }

    pub(super) fn devices(&mut self, monitor: &Monitor) {
        let mut next = Vec::new();
        for d in &monitor.playback {
            next.push(Device::new(
                &d.id,
                &d.name,
                "output",
                &monitor.default_output,
            ));
        }
        for d in &monitor.inputs {
            next.push(Device::new(&d.id, &d.name, "input", &monitor.default_input));
        }
        if let Some(previous) = self.devices.take() {
            for old in &previous {
                if !next.iter().any(|d| old.key == d.key) {
                    let action = if old.kind == "input" {
                        "Input disconnected"
                    } else {
                        "Output disconnected"
                    };
                    self.push(Event::new("device", action, &old.name));
                }
            }
            for device in &next {
                let old = previous.iter().find(|d| d.key == device.key);
                let input = device.kind == "input";
                if old.is_none() {
                    let action = if input {
                        "Input connected"
                    } else {
                        "Output connected"
                    };
                    self.push(Event::new("device", action, &device.name));
                }
                if device.is_default && !old.is_some_and(|d| d.is_default) {
                    let action = if input {
                        "Default input changed"
                    } else {
                        "Default output changed"
                    };
                    self.push(Event::new("device", action, &device.name));
                }
            }
        }
        self.devices = Some(next);
    }

    pub(super) fn observe(
        &mut self,
        profile: &Profile,
        detector: &Detector,
        phase: &'static str,
        enabled: bool,
        preview: bool,
        held: bool,
    ) {
        if self.paused == enabled {
            self.paused = !enabled;
            let action = if enabled {
                "Ducking enabled"
            } else {
                "Ducking paused"
            };
            self.push(Event::new("control", action, ""));
        }
        if self.preview != preview {
            self.preview = preview;
            let action = if preview {
                "Preview started"
            } else {
                "Preview ended"
            };
            let mut event = Event::new("control", action, "");
            event.reduction = preview.then_some(profile.reduction);
            self.push(event);
        }
        if self.held != held {
            self.held = held;
            let action = if held {
                "Push to talk pressed"
            } else {
                "Push to talk released"
            };
            let mut event = Event::new("control", action, "");
            event.reduction = held.then_some(profile.reduction);
            self.push(event);
        }

        let firing = if enabled {
            detector.firing.as_slice()
        } else {
            &[]
        };
        for i in (0..self.firing.len()).rev() {
            if !firing.contains(&self.firing[i].0) {
                let (_, name) = self.firing.swap_remove(i);
                self.push(Event::new("trigger", "Trigger stopped", &name));
            }
        }
        for id in firing {
            if self.firing.iter().any(|(active, _)| active == id) {
                continue;
            }
            if let Some((i, t)) = profile
                .triggers
                .iter()
                .enumerate()
                .find(|(_, t)| &t.id == id)
            {
                let mut event = Event::new("trigger", "Trigger started", &t.name);
                event.level_db = detector.level_db(i, t);
                event.threshold_db = Some(t.threshold_db);
                event.reduction = Some(t.reduction.unwrap_or(profile.reduction));
                self.firing.push((id.clone(), event.name.clone()));
                self.push(event);
            }
        }
        let phase = if !enabled && phase == "listening" {
            "paused"
        } else {
            phase
        };
        if self.phase != Some(phase) {
            let previous = self.phase.replace(phase);
            let action = match (previous, phase) {
                (None | Some("listening" | "paused"), "attack" | "ducked") => "Ducking started",
                (_, "hold") => "Hold started",
                (_, "release") => "Fading back",
                (Some("attack" | "ducked" | "hold" | "release"), "listening" | "paused") => {
                    "Ducking ended"
                }
                _ => return,
            };
            self.push(Event::new("ducking", action, ""));
        }
    }

    pub(super) fn snapshot(
        &self,
        profile: &Profile,
        detector: &Detector,
        monitor: &Monitor,
        sources: &[Source],
        originals: &HashMap<(usize, usize), f32>,
    ) -> Value {
        let triggers = profile
            .triggers
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let source = sources.iter().find(|s| s.id == t.id);
                let input = t.id.starts_with("input:");
                let mode = if input {
                    if t.direct_input { "direct" } else { "input" }
                } else if t.isolate_app {
                    "isolated"
                } else {
                    "session"
                };
                json!({
                    "name": label(&t.name), "kind": if input { "input" } else { "app" },
                    "enabled": t.enabled, "active": self.firing.iter().any(|(id, _)| *id == t.id),
                    "levelDb": detector.level_db(i, t), "thresholdDb": t.threshold_db,
                    "status": status(source), "mode": mode,
                    "reduction": t.reduction.unwrap_or(profile.reduction)
                })
            })
            .collect::<Vec<_>>();
        let mut sessions = Vec::new();
        let mut numbers = HashMap::new();
        for (output, device) in monitor.playback.iter().enumerate() {
            let Ok(meters) = &device.sessions else {
                continue;
            };
            for (index, meter) in meters.iter().enumerate() {
                if meter.session.is_none() && meter.id.is_empty() {
                    continue;
                }
                let number = numbers.entry(&meter.id).or_insert(0_usize);
                *number += 1;
                let current = meter.volume();
                let original = originals.get(&(output, index)).copied().or(current);
                sessions.push(json!({
                    "name": label(&meter.name), "number": *number, "device": label(&device.name),
                    "active": meter.active(), "muted": meter.muted(), "isolated": meter.app_status.is_some(),
                    "role": role(profile, &meter.id),
                    "original": original.map(|v| v * 100.0), "current": current.map(|v| v * 100.0),
                    "peakDb": meter.peak.map(|p| 20.0 * p.max(0.0001).log10())
                }));
            }
        }
        json!({
            "phase": self.phase.unwrap_or("listening"),
            "triggers": triggers, "sessions": sessions,
            "devices": self.devices.as_deref().unwrap_or_default(), "events": self.events
        })
    }
}

fn status(source: Option<&Source>) -> &'static str {
    let Some(source) = source else {
        return "offline";
    };
    if source.muted {
        return "muted";
    }
    match source.app_status.or(source.input_status) {
        Some("error") => "error",
        Some("starting") => "starting",
        _ if source.peak_db.is_none() => "unavailable",
        _ => "live",
    }
}

fn role(profile: &Profile, id: &str) -> &'static str {
    if target_limits(profile, id, 0.0, 0.0).is_some() {
        "target"
    } else if profile.triggers.iter().any(|t| t.id == id) {
        "trigger"
    } else if profile.exclusions.iter().any(|e| e.id == id) {
        "excluded"
    } else if profile.targets.iter().any(|t| t.id == id && !t.enabled) {
        "disabled"
    } else {
        "other"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app_audio,
        audio::{Meter, Output},
        config::{Mode, Settings, Target},
        worker::{Command, Playback, sources},
    };
    use std::time::Instant;

    fn output(id: &str) -> Output {
        Output {
            id: id.into(),
            name: "Headset".into(),
            sessions: Ok(Vec::new()),
        }
    }

    #[test]
    fn devices_with_identical_labels_are_distinct_and_ids_are_not_serialized() {
        assert_eq!(label("Headset / Speakers"), "Headset / Speakers");
        assert_eq!(label("D:/Apps/Discord.exe"), "Discord.exe");
        assert_eq!(label("input:private"), "Audio device");
        let mut diag = Diagnostics::default();
        let mut monitor = Monitor::default();
        monitor.playback.push(output("output:privateA"));
        diag.devices(&monitor);
        assert!(diag.events.is_empty());
        monitor.playback[0] = output("output:privateB");
        monitor
            .inputs
            .push(Meter::simulated("input:privateC", "Mic", 0.0));
        monitor.default_input = "input:privateC".into();
        diag.devices(&monitor);
        diag.devices(&monitor);
        let actions = diag.events.iter().map(|e| e.action).collect::<Vec<_>>();
        assert_eq!(
            actions,
            [
                "Default input changed",
                "Input connected",
                "Output connected",
                "Output disconnected"
            ]
        );
        let data = diag.snapshot(
            Settings::default().profile(),
            &Detector::default(),
            &monitor,
            &sources(&monitor),
            &HashMap::new(),
        );
        assert_eq!(data["devices"][1]["isDefault"], true);
        assert!(!data.to_string().contains("private"));
    }

    #[test]
    fn use_real_gate_levels_and_keep_sibling_sessions_and_originals_separate() {
        let mut settings = Settings::default();
        let profile = &mut settings.profiles[0];
        profile.confirm_ms = 0;
        let trigger = &mut profile.triggers[0];
        trigger.smoothing_ms = 0;
        trigger.gain_db = 6;
        trigger.name = r"C:\private\Discord.exe".into();
        trigger.reduction = Some(55);
        let mut monitor = Monitor::default();
        let mut headset = output("output:private");
        let mut chat = Meter::simulated(&trigger.id, "Discord.exe", 0.1);
        chat.app_status = Some(app_audio::Status::Live);
        headset.sessions = Ok(vec![
            chat,
            Meter::simulated("app:game.exe", "Game", 0.0),
            Meter::simulated("app:game.exe", "Game", 0.5),
        ]);
        monitor.playback.push(headset);
        let mut detector = Detector::default();
        detector.tick(profile, &monitor, Instant::now());
        let mut diag = Diagnostics::default();
        diag.observe(profile, &detector, "attack", true, false, false);
        diag.observe(profile, &detector, "ducked", true, false, false);
        assert_eq!(diag.events.len(), 2);
        let originals = HashMap::from([((0, 1), 0.6), ((0, 2), 0.8)]);
        let data = diag.snapshot(profile, &detector, &monitor, &sources(&monitor), &originals);
        assert_eq!(data["triggers"][0]["active"], true);
        assert_eq!(data["triggers"][0]["mode"], "isolated");
        assert_eq!(data["triggers"][1]["status"], "offline");
        let event = &data["events"][1];
        assert_eq!(event["action"], "Trigger started");
        assert_eq!(event["levelDb"], -14.0);
        assert_eq!(event["thresholdDb"], -38);
        assert_eq!(event["reduction"], 55);
        assert_eq!(event["name"], "Discord.exe");
        assert!(event["time"].as_u64().unwrap() > 0);
        assert!(!data.to_string().contains("private"));
        let sessions = &data["sessions"];
        assert_eq!(sessions[0]["role"], "trigger");
        assert_eq!(sessions[0]["isolated"], true);
        assert_eq!(sessions[1]["role"], "target");
        assert_eq!(sessions[1]["number"], 1);
        assert_eq!(sessions[2]["number"], 2);
        assert_eq!(sessions[1]["original"].as_f64().unwrap().round(), 60.0);
        assert_eq!(sessions[2]["original"], 80.0);
        assert_eq!(sessions[1]["peakDb"], -80.0);
        assert!(sessions[1]["current"].is_null());
        diag.observe(profile, &detector, "listening", false, false, false);
        assert!(diag.firing.is_empty());
        assert_eq!(diag.phase, Some("paused"));
    }

    #[test]
    fn target_roles_follow_engine_rules() {
        let mut profile = Settings::default().profiles.remove(0);
        profile.triggers[0].enabled = false;
        assert_eq!(role(&profile, "app:discord.exe"), "trigger");
        profile.mode = Mode::Selected;
        assert_eq!(role(&profile, "app:game.exe"), "other");
        profile.targets.push(Target {
            id: "app:game.exe".into(),
            name: "Game".into(),
            enabled: false,
            min: 0,
            max: 100,
            threshold_db: -80,
        });
        assert_eq!(role(&profile, "app:game.exe"), "disabled");
        profile.exclusions.push(crate::config::Source {
            id: "system".into(),
            name: "System".into(),
        });
        assert_eq!(role(&profile, "system"), "excluded");
    }

    #[test]
    fn hidden_history_is_bounded_and_clear_does_not_replay_held_or_preview() {
        let mut state = Playback::default();
        let mut settings = Settings::default();
        let detector = Detector::default();
        for i in 0..150 {
            state.diagnostics.observe(
                settings.profile(),
                &detector,
                "ducked",
                true,
                i == 149,
                i % 2 == 1,
            );
        }
        assert!(!state.diagnostics.visible);
        assert_eq!(state.diagnostics.events.len(), CAPACITY);
        assert_eq!(state.diagnostics.events[0].action, "Push to talk pressed");
        assert_eq!(state.diagnostics.events[1].action, "Preview started");
        for request in [
            r#"{"type":"diagnostics","active":true}"#,
            r#"{"type":"clearDiagnostics"}"#,
        ] {
            let command: Command = serde_json::from_str(request).unwrap();
            assert!(!state.command(command, &mut settings, Instant::now()));
        }
        assert!(state.diagnostics.visible);
        state
            .diagnostics
            .observe(settings.profile(), &detector, "ducked", true, true, true);
        assert!(state.diagnostics.events.is_empty());
        state
            .diagnostics
            .observe(settings.profile(), &detector, "hold", true, false, false);
        state
            .diagnostics
            .observe(settings.profile(), &detector, "release", true, false, false);
        state.diagnostics.observe(
            settings.profile(),
            &detector,
            "listening",
            true,
            false,
            false,
        );
        assert_eq!(state.diagnostics.events[0].action, "Ducking ended");
        assert_eq!(state.diagnostics.events[1].action, "Fading back");
        assert_eq!(state.diagnostics.events[2].action, "Hold started");
    }

    #[test]
    #[ignore = "requires the Windows cDuck controller to be free"]
    fn worker_publishes_detail_only_when_open_without_audio_targets() {
        use crate::worker::{Worker, start_in};
        use std::{fs, thread, time::Duration};

        fn wait_for(worker: &Worker, ready: impl Fn(&Value) -> bool) -> Value {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let frame = worker.frame();
                if ready(&frame) {
                    return frame;
                }
                assert!(
                    Instant::now() < deadline,
                    "Timed out waiting for the worker"
                );
                thread::sleep(Duration::from_millis(10));
            }
        }

        // Exercise real worker messages without opening a microphone, reading
        // the keyboard, or changing any Windows mixer volumes.
        let id = windows::core::GUID::new().unwrap();
        let dir = std::env::temp_dir().join(format!("cduck-diagnostics-{id:?}"));
        let mut settings = Settings::default();
        settings.profiles[0].triggers.clear();
        settings.profiles[0].targets.clear();
        settings.profiles[0].mode = Mode::Selected;
        settings.save(&dir).unwrap();
        let mut worker = start_in(dir.clone(), |_| false).unwrap();
        worker.send(r#"{"type":"test"}"#).unwrap();
        let hidden = wait_for(&worker, |f| f["testing"] == true);
        assert!(hidden.get("diagnostics").is_none());
        worker
            .send(r#"{"type":"diagnostics","active":true}"#)
            .unwrap();
        let open = wait_for(&worker, |f| f["diagnostics"].is_object());
        assert!(
            open["diagnostics"]["events"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["action"] == "Preview started")
        );
        worker.send(r#"{"type":"enable","enabled":false}"#).unwrap();
        wait_for(&worker, |f| f["diagnostics"]["phase"] == "paused");
        worker.send(r#"{"type":"clearDiagnostics"}"#).unwrap();
        wait_for(&worker, |f| f["diagnostics"]["events"] == json!([]));
        worker
            .send(r#"{"type":"diagnostics","active":false}"#)
            .unwrap();
        wait_for(&worker, |f| f.get("diagnostics").is_none());
        drop(worker);
        fs::remove_file(dir.join("settings.json")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
