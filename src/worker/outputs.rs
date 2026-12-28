// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Follow the default Windows playback endpoint, even with no playing sessions.
use super::{Monitor, Playback, Settings};
use crate::config::{OutputAction, Source};
use serde::Serialize;
use std::sync::Arc;

#[derive(Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outputs {
    devices: Vec<Source>,
    pub(super) default_id: String,
}

impl Outputs {
    fn read(monitor: &Monitor) -> Self {
        let devices = monitor
            .playback
            .iter()
            .filter(|output| !output.id.is_empty())
            .map(|output| Source {
                id: output.id.clone(),
                name: output.name.clone(),
            })
            .collect();
        Self {
            devices,
            default_id: monitor.default_output.clone(),
        }
    }
}

impl Playback {
    pub(super) fn scan_outputs(&mut self, monitor: &Monitor, settings: &mut Settings) -> bool {
        // A transient failure while listing outputs is not an unplug. Don't
        // re-apply a rule and erase a manual override when the API recovers.
        if monitor.output_scan_failed {
            return false;
        }
        let next = Outputs::read(monitor);
        if *self.outputs == next {
            return false;
        }
        let changed = self.outputs.default_id != next.default_id;
        self.outputs = Arc::new(next);
        // A rename, a secondary device arriving, or an ordinary rescan
        // must not undo a manual override on the current output.
        if !changed {
            return false;
        }
        let previous = settings.active;
        let action = settings.output_action(&self.outputs.default_id);
        let reset = self.apply_rule(settings, action);
        if settings.active != previous {
            self.diagnostics.profile_changed();
        }
        reset
    }

    // A matched rule ends any preview and clears the old mix. Unconfigured
    // outputs, including a gap during unplug, leave the user's choices alone.
    pub(super) fn apply_rule(
        &mut self,
        settings: &mut Settings,
        action: Option<OutputAction>,
    ) -> bool {
        let Some(action) = action else {
            return false;
        };
        self.enabled = action.enabled;
        self.test_until = None;
        if let Some(index) = action.profile {
            settings.active = index;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        audio::Output,
        config::{OutputRole, OutputRule},
        worker::Command,
    };
    use std::time::Instant;

    const SPEAKERS: &str = "output:speakers";
    const HEADSET: &str = "output:headset";

    fn configured() -> Settings {
        let mut settings = Settings {
            output_switching: true,
            ..Settings::default()
        };
        let mut gaming = settings.profile().clone();
        gaming.name = "Gaming".into();
        settings.profiles.push(gaming);
        for (id, enabled, profile) in [(SPEAKERS, false, None), (HEADSET, true, Some(1))] {
            settings.output_rules.push(OutputRule {
                id: id.into(),
                name: "USB Audio".into(),
                role: None,
                enabled,
                profile,
            });
        }
        settings.validate().unwrap();
        settings
    }

    fn devices(default: &str) -> Monitor {
        let mut m = Monitor::default();
        m.default_output = default.into();
        for id in [SPEAKERS, HEADSET] {
            m.playback.push(Output {
                id: id.into(),
                name: "USB Audio".into(),
                sessions: Ok(vec![]),
            });
        }
        m
    }

    fn edit(
        state: &mut Playback,
        settings: &mut Settings,
        change: impl FnOnce(&mut Settings),
    ) -> bool {
        let mut next = settings.clone();
        change(&mut next);
        next.validate().unwrap();
        state.command(Command::Save { settings: next }, settings, Instant::now())
    }

    #[test]
    fn tray_sync_waits_for_manual_commands_and_keeps_ids_out_of_frames() {
        use crate::worker::{Published, Worker};
        use std::sync::{Mutex, mpsc};

        let (sender, receiver) = mpsc::channel();
        let (_, icons) = crate::app_icons::start();
        let mut worker = Worker {
            settings: configured(),
            enabled: true,
            outputs: Arc::default(),
            icons,
            dir: Default::default(),
            frame: Arc::new(Mutex::new(Published {
                data: serde_json::json!({"enabled":true}),
                activity: Default::default(),
                outputs: Arc::new(Outputs::read(&devices(HEADSET))),
                active: 1,
                enabled: true,
                revision: 0,
            })),
            revision: 0,
            visible: true,
            sender,
            handle: None,
        };
        assert!(worker.sync_outputs());
        assert_eq!(worker.settings.active, 1);
        assert!(!worker.frame().to_string().contains(HEADSET));
        worker.submit(Command::Enable { enabled: false }).unwrap();
        let _request = receiver.recv().unwrap();
        assert!(!worker.sync_outputs());
        assert!(!worker.enabled, "older snapshot cannot undo a manual pause");
        worker.frame.lock().unwrap().revision = 1;
        worker.sync_outputs();
        assert!(worker.enabled, "accept the next acknowledged rule");
    }

    #[test]
    fn transient_output_scan_failure_does_not_reapply_rules_on_recovery() {
        let mut settings = configured();
        let mut state = Playback::default();
        assert!(state.scan_outputs(&devices(HEADSET), &mut settings));
        state.enabled = false;
        let mut unavailable = Monitor::default();
        unavailable.output_scan_failed = true;
        assert!(!state.scan_outputs(&unavailable, &mut settings));
        assert_eq!(state.outputs.default_id, HEADSET);
        assert!(!state.scan_outputs(&devices(HEADSET), &mut settings));
        assert!(!state.enabled);
        // An actual unplug and reconnect still applies the rule.
        assert!(!state.scan_outputs(&Monitor::default(), &mut settings));
        assert!(state.scan_outputs(&devices(HEADSET), &mut settings));
        assert!(state.enabled);
    }

    #[test]
    fn switching_is_opt_in_and_disabling_preserves_rules_and_current_mix() {
        let mut settings = configured();
        let rules = settings.output_rules.clone();
        settings.output_switching = false;
        let mut state = Playback::default();
        assert!(!state.scan_outputs(&devices(SPEAKERS), &mut settings));
        assert!(state.enabled);
        assert!(edit(&mut state, &mut settings, |s| s.output_switching = true));
        assert!(!state.enabled);
        assert!(!edit(&mut state, &mut settings, |s| s.output_switching = false));
        assert!(!state.scan_outputs(&devices(HEADSET), &mut settings));
        assert!(!state.enabled);
        assert_eq!(settings.active, 0);
        assert_eq!(settings.output_rules, rules);
        assert!(edit(&mut state, &mut settings, |s| s.output_switching = true));
        assert!(state.enabled);
        assert_eq!(settings.active, 1);
    }

    #[test]
    fn manual_device_roles_follow_endpoint_ids_even_when_both_outputs_say_headset() {
        let mut settings = configured();
        settings.output_switching = false;
        settings.output_rules[0].role = Some(OutputRole::Speakers);
        settings.output_rules[1].role = Some(OutputRole::Headset);
        let mut monitor = devices(SPEAKERS);
        for rule in &mut settings.output_rules {
            rule.name = "Headset".into();
        }
        for output in &mut monitor.playback {
            output.name = "Headset".into();
        }
        let mut state = Playback::default();
        assert!(!state.scan_outputs(&monitor, &mut settings));
        assert!(state.enabled);
        assert!(edit(&mut state, &mut settings, |s| s.output_switching = true));
        assert!(!state.enabled);
        monitor.playback.reverse();
        monitor.default_output = HEADSET.into();
        assert!(state.scan_outputs(&monitor, &mut settings));
        assert!(state.enabled);
        assert_eq!(settings.profile().name, "Gaming");
        // A user can customize the speakers' action independently of the role.
        assert!(!edit(&mut state, &mut settings, |s| s.output_rules[0]
            .enabled = true));
        monitor.default_output = SPEAKERS.into();
        assert!(state.scan_outputs(&monitor, &mut settings));
        assert!(state.enabled);
    }

    #[test]
    fn default_endpoint_changes_without_replugging_cancel_preview_and_reset_the_old_mix() {
        let mut settings = configured();
        let mut state = Playback::default();
        // Same friendly names, no playback sessions, both remain plugged in.
        assert!(state.scan_outputs(&devices(HEADSET), &mut settings));
        assert_eq!(settings.profile().name, "Gaming");
        let now = Instant::now();
        state.command(Command::Test, &mut settings, now);
        assert!(state.testing(now));
        assert!(state.scan_outputs(&devices(SPEAKERS), &mut settings));
        assert!(!state.enabled && !state.testing(now));
        assert_eq!(settings.active, 1);
        assert!(!state.scan_outputs(&devices(""), &mut settings));
        assert!(!state.scan_outputs(&devices("output:monitor"), &mut settings));
        assert!(!state.enabled);
        assert!(state.scan_outputs(&devices(HEADSET), &mut settings));
        assert!(state.enabled);
        let payload = serde_json::to_value(state.outputs.as_ref()).unwrap();
        assert_eq!(payload["defaultId"], HEADSET);
        assert_eq!(payload["devices"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn manual_overrides_survive_rescans_renames_and_unrelated_edits() {
        let mut settings = configured();
        let mut state = Playback::default();
        let mut m = devices(HEADSET);
        assert!(state.scan_outputs(&m, &mut settings));
        state.command(
            Command::Enable { enabled: false },
            &mut settings,
            Instant::now(),
        );
        assert!(edit(&mut state, &mut settings, |s| s.active = 0));
        assert!(!state.scan_outputs(&m, &mut settings));
        m.playback[1].name = "New name".into();
        m.playback.reverse();
        assert!(!state.scan_outputs(&m, &mut settings));
        m.playback.pop();
        assert!(!state.scan_outputs(&m, &mut settings));
        assert!(!edit(&mut state, &mut settings, |s| s.output_rules[0]
            .enabled = true));
        assert!(!edit(&mut state, &mut settings, |s| s.toggle_sounds = false));
        assert!(!state.enabled);
        assert_eq!(settings.active, 0);
        // Edit the current device to enable without changing profiles.
        assert!(edit(&mut state, &mut settings, |s| s.output_rules[1]
            .profile = None));
        assert!(state.enabled);
        assert_eq!(settings.active, 0);
        assert!(!edit(&mut state, &mut settings, |s| s.output_rules.clear()));
        assert!(state.enabled);
    }

    #[test]
    fn removing_an_earlier_profile_keeps_the_rule_without_undoing_a_pause() {
        let mut settings = configured();
        let mut state = Playback::default();
        state.scan_outputs(&devices(HEADSET), &mut settings);
        state.command(
            Command::Enable { enabled: false },
            &mut settings,
            Instant::now(),
        );
        edit(&mut state, &mut settings, |s| {
            s.profiles.remove(0);
            s.active = 0;
            s.output_rules[1].profile = Some(0);
        });
        assert!(!state.enabled);
        assert_eq!(settings.profile().name, "Gaming");
        state.scan_outputs(&devices(SPEAKERS), &mut settings);
        state.scan_outputs(&devices(HEADSET), &mut settings);
        assert!(state.enabled);
    }
}
