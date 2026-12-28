// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! The recovery window uses temporary tokens. Only the audio thread can map
//! a token to a journal entry and the exact Windows slider it belongs to.
use super::{Binding, Channel, Gate, Journal, Mixer, Monitor, Saved, Volume, same};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    sync::atomic::{AtomicU64, Ordering},
};

const STALE: &str = "That volume is no longer pending.";
const OFFLINE: &str = "The session is offline. cDuck will check its volume when it returns.";
const UNAVAILABLE: &str = "Windows could not read this volume. Try again.";

pub(super) fn next_token() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Serialize)]
pub struct RecoveryEntry {
    token: String,
    name: String,
    number: usize,
    device: Option<String>,
    original: f32,
    last: f32,
    current: Option<f32>,
    status: &'static str,
}

// Only pass display names to the WebView. Older journals did not save a
// display name, and Windows session identifiers can contain private paths.
fn app_name(name: &str) -> &str {
    if name == "System sounds"
        || (name.to_ascii_lowercase().ends_with(".exe")
            && !name.contains(['\\', '/', ':', '|', '{', '}'])
            && !name.chars().any(char::is_control))
    {
        name
    } else {
        "Unknown app"
    }
}

impl Saved {
    fn entry<V: Volume>(
        &self,
        live: Option<(&Channel<V>, &str)>,
        ambiguous: bool,
    ) -> RecoveryEntry {
        let current = live
            .and_then(|(c, _)| c.volume.read().ok())
            .filter(|value| (0.0..=1.0).contains(value));
        let status = match (live, current) {
            (None, _) if ambiguous => "ambiguous",
            (None, _) => "offline",
            (Some((channel, _)), _) if matches!(channel.gate, Gate::Pending) => "unavailable",
            (_, None) => "unavailable",
            (_, Some(level)) if !same(level, self.last) => "changed",
            _ => "ready",
        };
        let name = live.map_or(self.name.as_str(), |(c, _)| &c.name);
        RecoveryEntry {
            token: self.token.to_string(),
            name: app_name(name).into(),
            number: 0,
            device: live
                .map(|(_, label)| label)
                .filter(|s| {
                    !s.contains(['\\', '|', '{', '}'])
                        && !s.starts_with('/')
                        && !s.starts_with("output:")
                        && !s.contains(":/")
                })
                .map(str::to_owned),
            original: self.baseline * 100.0,
            last: self.last * 100.0,
            current: current.map(|v| v * 100.0),
            status,
        }
    }
}

impl Binding {
    fn live_output<'a>(&self, monitor: &'a Monitor) -> Option<&'a str> {
        let device = monitor.playback.get(self.output)?;
        let meter = device.sessions.as_ref().ok()?.get(self.index)?;
        (meter.id == self.source && !meter.playback_ended()).then_some(&device.name)
    }
}

impl Journal {
    fn lookup(&self, token: u64) -> Result<String, &'static str> {
        self.saved
            .iter()
            .find(|(_, saved)| saved.token == token)
            .map(|(instance, _)| instance.clone())
            .ok_or(STALE)
    }
}

impl<V: Volume> Channel<V> {
    fn restore_requested(
        &mut self,
        instance: &str,
        book: &mut Journal,
    ) -> Result<(), &'static str> {
        if matches!(self.gate, Gate::Pending) {
            return Err(UNAVAILABLE);
        }
        let saved = book.saved.get(instance).ok_or(STALE)?;
        // Recheck at click time, even on a steady hold when drive() can skip
        // polling. A user adjustment wins over a request based on an old row.
        let level = self.volume.read().map_err(|_| UNAVAILABLE)?;
        if !(0.0..=1.0).contains(&level) {
            return Err(UNAVAILABLE);
        }
        let unchanged = same(level, saved.last);
        if unchanged {
            self.volume
                .write(saved.baseline)
                .map_err(|_| "Windows could not restore this volume. Try again.")?;
        }
        // As with a manual slider adjustment, exempt this session until the
        // current duck ends. Other sessions from the same app remain ducked.
        self.gate = Gate::Manual;
        book.forget(instance);
        book.flush()
            .map_err(|_| "Could not save the recovery list. Check folder permissions.")?;
        if !unchanged {
            return Err("The volume changed outside cDuck. Your current level was kept.");
        }
        Ok(())
    }
}

impl Mixer {
    pub fn recovery_count(&self) -> usize {
        self.journal.as_ref().map_or(0, |book| book.saved.len())
    }

    pub fn recovery(&self, monitor: &Monitor) -> Option<Vec<RecoveryEntry>> {
        let book = self.journal.as_ref()?;
        let pending: HashSet<_> = self
            .bindings
            .values()
            .filter(|b| matches!(b.channel.gate, Gate::Pending) && !b.channel.group.is_empty())
            .map(|b| b.channel.group.as_str())
            .collect();
        // Match the session numbers shown in Diagnostics. Include siblings
        // with no pending volume so a restore doesn't renumber live rows.
        let mut counts = HashMap::new();
        let mut next = |name: &str| {
            let count = counts.entry(name.to_lowercase()).or_insert(0_usize);
            *count += 1;
            *count
        };
        let mut numbers = HashMap::new();
        for (output, device) in monitor.playback.iter().enumerate() {
            if let Ok(sessions) = &device.sessions {
                for (index, meter) in sessions.iter().enumerate() {
                    if !meter.id.is_empty() {
                        numbers.insert((output, index), next(&meter.name));
                    }
                }
            }
        }
        let mut entries = Vec::with_capacity(book.saved.len());
        for (instance, saved) in &book.saved {
            let live = self
                .bindings
                .get(instance)
                .filter(|_| self.generation == Some(monitor.generation))
                .and_then(|b| Some((b, b.live_output(monitor)?)));
            let mut row = saved.entry(
                live.map(|(binding, device)| (&binding.channel, device)),
                pending.contains(saved.group.as_str()),
            );
            row.number = live
                .and_then(|(b, _)| numbers.get(&(b.output, b.index)))
                .copied()
                .unwrap_or_else(|| next(&row.name));
            entries.push(row);
        }
        Some(entries)
    }

    pub fn restore_volume(&mut self, token: u64, monitor: &Monitor) -> Result<(), &'static str> {
        let book = self
            .journal
            .as_mut()
            .ok_or("Volume recovery is unavailable.")?;
        let instance = book.lookup(token)?;
        // Never guess at a substitute by name or volume. Only reconnect()
        // can transfer a pending record to a different session.
        let binding = self
            .bindings
            .get_mut(&instance)
            .filter(|b| {
                self.generation == Some(monitor.generation) && b.live_output(monitor).is_some()
            })
            .ok_or(OFFLINE)?;
        binding.channel.restore_requested(&instance, book)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::tests::{DUCK, channel, scratch};
    use serde_json::json;
    use std::cell::Cell;

    #[test]
    fn restore_only_the_selected_session_for_the_rest_of_this_duck() {
        let mut book = scratch();
        let mut first = channel();
        let mut sibling = channel();
        sibling.volume.set(0.25);
        first.drive("one", &mut book, Some(DUCK), None).unwrap();
        sibling.drive("two", &mut book, Some(DUCK), None).unwrap();
        let saved = &book.saved["one"];
        let entry = saved.entry(Some((&first, "Headset")), false);
        assert_eq!(entry.status, "ready");
        assert_eq!(entry.name, "Game.exe");
        assert_eq!(entry.device.as_deref(), Some("Headset"));
        assert!(same(entry.original, 80.0));
        assert!(same(entry.last, 32.0));
        assert_eq!(entry.current, Some(entry.last));
        let token = saved.token;
        let key = book.lookup(token).unwrap();
        first.restore_requested(&key, &mut book).unwrap();
        assert!(book.lookup(token).is_err());
        first.drive("one", &mut book, Some(DUCK), None).unwrap();
        sibling.drive("two", &mut book, Some(DUCK), None).unwrap();
        assert!(same(first.volume.get(), 0.8));
        assert!(same(sibling.volume.get(), 0.1));
        assert_eq!(book.saved.len(), 1);
        first.drive("one", &mut book, None, None).unwrap();
        first.drive("one", &mut book, Some(DUCK), None).unwrap();
        assert!(same(first.volume.get(), 0.32));
        assert!(book.lookup(token).is_err());
        first.restore("one", &mut book).unwrap();
        sibling.restore("two", &mut book).unwrap();
        book.flush().unwrap();
    }

    #[test]
    fn user_adjustment_between_snapshot_and_click_is_protected() {
        let mut book = scratch();
        let mut app = channel();
        app.drive("one", &mut book, Some(DUCK), None).unwrap();
        app.volume.set(0.12);
        let entry = book.saved["one"].entry(Some((&app, "Headset")), false);
        assert_eq!(entry.status, "changed");
        assert!(app.restore_requested("one", &mut book).is_err());
        assert!(book.saved.is_empty());
        assert!(!book.path.exists());
        app.drive("one", &mut book, Some(DUCK), None).unwrap();
        assert_eq!(app.volume.get(), 0.12);
    }

    #[test]
    fn replacement_does_not_inherit_a_stale_restore_request() {
        let mut book = scratch();
        let mut app = channel();
        app.drive("old", &mut book, Some(DUCK), None).unwrap();
        let original_token = book.saved["old"].token;
        let mut next = channel();
        next.volume.set(app.volume.get());
        next.gate = Gate::Pending;
        app.disconnect("old", &mut book);
        next.reconnect("new", &mut book, &HashSet::new(), true)
            .unwrap();
        assert!(book.lookup(original_token).is_err());
        assert_eq!(book.saved["new"].name, "Game.exe");
        next.restore_requested("new", &mut book).unwrap();
        assert_eq!(next.volume.get(), 0.8);
    }

    #[test]
    fn offline_row_never_impersonates_a_live_sibling() {
        use crate::audio::{Meter, Output};
        let mut book = scratch();
        let mut old = channel();
        old.drive("old", &mut book, Some(DUCK), None).unwrap();
        let token = book.saved["old"].token;
        let mut monitor = Monitor::default();
        monitor.playback.push(Output {
            id: "output:test".into(),
            name: "Headset".into(),
            sessions: Ok(vec![Meter::simulated("app:game.exe", "game.exe", 0.32)]),
        });
        let mut mixer = Mixer {
            generation: Some(monitor.generation),
            bindings: HashMap::new(),
            journal: Some(book),
            warning: None,
        };
        let entries = mixer.recovery(&monitor).unwrap();
        assert_eq!(entries[0].status, "offline");
        assert_eq!(entries[0].number, 2);
        assert_eq!(mixer.restore_volume(token, &monitor), Err(OFFLINE));
        assert_eq!(mixer.recovery_count(), 1);
        old.restore("old", mixer.journal.as_mut().unwrap()).unwrap();
    }

    #[test]
    fn legacy_and_ambiguous_records_never_expose_windows_identifiers() {
        let saved: Saved = serde_json::from_value(json!({
            "group": "private/personal-file.exe", "baseline":0.8, "last":0.3, "timestamp":42
        }))
        .unwrap();
        let row = saved.entry::<Cell<f32>>(None, false);
        assert_eq!(row.status, "offline");
        assert!(row.current.is_none());
        assert_eq!(row.name, "Unknown app");
        assert!(!serde_json::to_string(&row).unwrap().contains("private"));
        assert_eq!(saved.entry::<Cell<f32>>(None, true).status, "ambiguous");
        let mut app = channel();
        app.name = r"C:\private\app.exe".into();
        let row = saved.entry(Some((&app, "C:/private")), false);
        assert!(!serde_json::to_string(&row).unwrap().contains("private"));
        let data = serde_json::to_value(&saved).unwrap();
        assert!(data.get("token").is_none());
        let loaded: Saved = serde_json::from_value(data).unwrap();
        assert_ne!(loaded.token, saved.token);
    }

    #[test]
    fn windows_write_failures_keep_the_record_for_retry() {
        struct FailingVolume(f32);
        impl Volume for FailingVolume {
            fn read(&self) -> windows::core::Result<f32> {
                Ok(self.0)
            }
            fn write(&self, _: f32) -> windows::core::Result<()> {
                Err(windows::Win32::Foundation::E_FAIL.into())
            }
        }
        let mut book = scratch();
        let mut app = channel();
        app.drive("one", &mut book, Some(DUCK), None).unwrap();
        let mut failed = Channel {
            volume: FailingVolume(app.volume.get()),
            group: app.group.clone(),
            name: app.name.clone(),
            gate: Gate::Latched,
        };
        assert!(failed.restore_requested("one", &mut book).is_err());
        assert!(book.saved.contains_key("one"));
        assert!(book.path.exists());
        app.restore_requested("one", &mut book).unwrap();
        assert!(!book.path.exists());
    }
}
