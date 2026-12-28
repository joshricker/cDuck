// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Per-session playback control. All COM handles stay on the audio thread.
//! Only the owning thread may drive the mixer or hold its recovery file.

use crate::audio::Monitor;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use windows::{
    Win32::{Media::Audio::ISimpleAudioVolume, System::Com::CoTaskMemFree},
    core::{Interface, PWSTR},
};

#[cfg(test)]
mod crash;
mod recovery;
pub use recovery::RecoveryEntry;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub reduction: f32,
    pub min: f32,
    pub max: f32,
    pub threshold_db: i32,
}

impl Limits {
    fn level(self, baseline: f32) -> f32 {
        // A quiet app must never get louder, even with a high volume floor.
        let floor = self.min.clamp(0.0, baseline);
        let ceiling = self.max.clamp(floor, baseline);
        (baseline * (1.0 - self.reduction)).clamp(floor, ceiling)
    }
}

trait Volume {
    fn read(&self) -> windows::core::Result<f32>;
    fn write(&self, level: f32) -> windows::core::Result<()>;
}

impl Volume for ISimpleAudioVolume {
    fn read(&self) -> windows::core::Result<f32> {
        // SAFETY: ISimpleAudioVolume controls this one playback session.
        unsafe { self.GetMasterVolume() }
    }

    fn write(&self, level: f32) -> windows::core::Result<()> {
        // SAFETY: Only normalized, finite levels reach this path. The optional
        // event context may be null. No endpoint volume or mute state is set.
        unsafe { self.SetMasterVolume(level, std::ptr::null()) }
    }
}

#[derive(Default)]
enum Gate {
    // Newly discovered or waiting for an unambiguous recovery match.
    #[default]
    Pending,
    Waiting,
    Latched,
    Manual,
}

struct Channel<V> {
    volume: V,
    group: String,
    name: String,
    gate: Gate,
}

// Windows persists app volumes. Recover only settings we can still identify
// as our own. If the user touched the slider, their choice takes precedence.
#[derive(Serialize, Deserialize)]
struct Saved {
    group: String,
    baseline: f32,
    last: f32,
    // A fade step is journaled before touching the mixer. If cDuck stops
    // partway through the batch, each slider can be at either exact level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous: Option<f32>,
    timestamp: u64,
    #[serde(default)]
    name: String,
    // A token identifies one ducking event, never a Windows session or path.
    #[serde(skip, default = "recovery::next_token")]
    token: u64,
}

impl Saved {
    fn matches(&self, level: f32) -> bool {
        same(level, self.last) || self.previous.is_some_and(|old| same(level, old))
    }

    fn reconnect(&mut self, level: f32, name: &str) {
        self.last = level;
        self.previous = None;
        self.token = recovery::next_token();
        name.clone_into(&mut self.name);
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn same(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.00001
}

const RECOVERY_SECONDS: u64 = 7 * 86400;

struct Journal {
    path: PathBuf,
    saved: BTreeMap<String, Saved>,
    dirty: bool,
}

impl Journal {
    fn open(dir: &Path) -> io::Result<Self> {
        let path = dir.join("volumes.json");
        let mut saved: BTreeMap<String, Saved> = match fs::read(&path) {
            Ok(data) => serde_json::from_slice(&data)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
            Err(error) => return Err(error),
        };
        let before = saved.len();
        saved.retain(|_, entry| {
            entry.previous = entry.previous.filter(|v| (0.0..entry.baseline).contains(v));
            (0.0..=1.0).contains(&entry.baseline)
                && (0.0..entry.baseline).contains(&entry.last)
                && now().abs_diff(entry.timestamp) < RECOVERY_SECONDS
        });
        Ok(Self {
            path,
            dirty: before != saved.len(),
            saved,
        })
    }

    fn forget(&mut self, instance: &str) {
        self.dirty |= self.saved.remove(instance).is_some();
    }

    fn flush(&mut self) -> io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        if self.saved.is_empty() {
            if let Err(error) = fs::remove_file(&self.path)
                && error.kind() != io::ErrorKind::NotFound
            {
                return Err(error);
            }
        } else {
            let temp = self.path.with_extension("tmp");
            // Sync the replacement before renaming it. A crash while writing
            // the temporary file must leave the previous journal readable.
            let mut file = match fs::File::create(&temp) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    fs::create_dir_all(self.path.parent().ok_or(error)?)?;
                    fs::File::create(&temp)?
                }
                result => result?,
            };
            file.write_all(&serde_json::to_vec(&self.saved)?)?;
            file.sync_all()?;
            drop(file);
            fs::rename(temp, &self.path)?;
        }
        self.dirty = false;
        Ok(())
    }

    // One durable journal write for the entire frame, regardless of how
    // many apps are fading. On a steady hold the next flush confirms the
    // final levels and subsequent ticks perform no disk I/O.
    fn commit<'a, V: Volume + 'a>(
        &mut self,
        changes: impl IntoIterator<Item = Change<'a, V>>,
    ) -> Result<(), String> {
        let result = self.flush();
        let mut warning = result.as_ref().err().map(|e| {
            format!(
                "Cannot save volume recovery data ({e}). Check free space and write access to the cDuck data folder."
            )
        });
        for change in changes {
            if let Err(error) = change.finish(self, result.is_ok()) {
                warning = Some(error);
            }
        }
        warning.map_or(Ok(()), Err)
    }
}

struct Change<'a, V> {
    channel: &'a mut Channel<V>,
    instance: &'a str,
    expected: f32,
}

impl<V: Volume> Change<'_, V> {
    fn finish(self, book: &mut Journal, persisted: bool) -> Result<(), String> {
        let saved = book.saved.get_mut(self.instance).expect("staged slider");
        let previous = saved.previous.take();
        book.dirty |= previous.is_some();
        let result = if persisted {
            // The user can move the slider while we're waiting for storage.
            match self.channel.volume.read() {
                Ok(level) if same(level, self.expected) => self.channel.volume.write(saved.last),
                Ok(_) => {
                    self.channel.gate = Gate::Manual;
                    book.forget(self.instance);
                    return Ok(());
                }
                Err(error) => Err(error),
            }
        } else {
            Ok(())
        };
        if !persisted || result.is_err() {
            // Never advance the working level on a failed disk or COM write.
            if let Some(old) = previous {
                saved.last = old;
            } else {
                book.forget(self.instance);
            }
        }
        result.map_err(|e| {
            format!(
                "Could not change the volume for {} ({e}). Check the app in Windows Volume mixer.",
                self.channel.name
            )
        })
    }
}

impl<V: Volume> Channel<V> {
    // A successful write to a stale handle does not prove that Windows
    // updated the level a replacement session will inherit. Keep the pair
    // on disk until the app returns. Respect a slider the user already moved.
    fn disconnect(&self, instance: &str, book: &mut Journal) {
        if let Some(saved) = book.saved.get(instance)
            && let Ok(level) = self.volume.read()
        {
            if saved.matches(level) {
                let _ = self.volume.write(saved.baseline);
            } else {
                book.forget(instance);
            }
        }
    }

    // Transfer the original volume before the first tick of a new session.
    // Let stage() use it directly if ducking is still in progress, avoiding a
    // jump to full volume. A live sibling's slider is never a recovery record.
    fn reconnect(
        &mut self,
        instance: &str,
        book: &mut Journal,
        live: &HashSet<String>,
        only_session: bool,
    ) -> windows::core::Result<()> {
        // A sibling that was already present when another session ended
        // cannot be its replacement, even if its slider happens to match.
        if !matches!(self.gate, Gate::Pending) {
            return Ok(());
        }
        if let Some(saved) = book.saved.get_mut(instance) {
            let level = self.volume.read()?;
            if !saved.matches(level) {
                book.forget(instance);
            } else {
                book.dirty |= saved.previous.is_some();
                saved.reconnect(level, &self.name);
            }
            self.gate = Gate::Waiting;
            return Ok(());
        }
        let mut candidates = book
            .saved
            .iter()
            .filter(|(key, saved)| {
                !self.group.is_empty() && saved.group == self.group && !live.contains(*key)
            })
            .peekable();
        let Some((old, entry)) = candidates.next() else {
            self.gate = Gate::Waiting;
            return Ok(());
        };
        // If a read fails, leave the level alone and retry on the next scan.
        let level = self.volume.read()?;
        if !only_session || candidates.peek().is_some() {
            if !entry.matches(level) && !candidates.any(|(_, s)| s.matches(level)) {
                self.gate = Gate::Waiting;
            }
            return Ok(());
        }
        let key = old.clone();
        if let Some(mut saved) = book.saved.remove(&key) {
            // A different value is the app's new baseline. Retire the old
            // record so a future slider change can't accidentally match it.
            if saved.matches(level) {
                saved.reconnect(level, &self.name);
                book.saved.insert(instance.into(), saved);
            }
            book.dirty = true;
        }
        self.gate = Gate::Waiting;
        Ok(())
    }

    fn restore(&mut self, instance: &str, book: &mut Journal) -> windows::core::Result<()> {
        self.gate = Gate::Waiting;
        if let Some(saved) = book.saved.get(instance) {
            if saved.matches(self.volume.read()?) {
                self.volume.write(saved.baseline)?;
            }
            book.forget(instance);
        }
        Ok(())
    }

    fn stage<'a>(
        &'a mut self,
        instance: &'a str,
        book: &mut Journal,
        limits: Option<Limits>,
        peak: Option<f32>,
    ) -> Result<Option<Change<'a, V>>, String> {
        if matches!(self.gate, Gate::Pending) {
            return Ok(None);
        }
        let Some(limits) = limits.filter(|l| {
            l.reduction.is_finite() && l.reduction > 0.0 && l.min.is_finite() && l.max.is_finite()
        }) else {
            self.restore(instance, book).map_err(|e| e.to_string())?;
            return Ok(None);
        };
        if matches!(self.gate, Gate::Manual) {
            return Ok(None);
        }
        if matches!(self.gate, Gate::Waiting) {
            if limits.threshold_db > -80
                && peak.is_none_or(|p| p < 10.0_f32.powf(limits.threshold_db as f32 / 20.0))
            {
                self.restore(instance, book).map_err(|e| e.to_string())?;
                return Ok(None);
            }
            self.gate = Gate::Latched;
        }
        let previous = book.saved.get_mut(instance);
        // During a steady hold there is no reason to poll the volume control.
        if previous
            .as_ref()
            .is_some_and(|s| same(limits.level(s.baseline), s.last))
        {
            return Ok(None);
        }
        let current = self.volume.read().map_err(|e| e.to_string())?;
        if !(0.0..=1.0).contains(&current) {
            return Err("Invalid volume reported by Windows".into());
        }
        if previous.as_ref().is_some_and(|s| !same(current, s.last)) {
            book.forget(instance);
            self.gate = Gate::Manual;
            return Ok(None);
        }
        let base = previous.as_ref().map_or(current, |s| s.baseline);
        let desired = limits.level(base);
        if same(desired, current) {
            return Ok(None);
        }
        if same(desired, base) {
            self.restore(instance, book).map_err(|e| e.to_string())?;
            return Ok(None);
        }
        if let Some(saved) = previous {
            saved.previous = Some(saved.last);
            saved.last = desired;
            saved.timestamp = now();
        } else {
            book.saved.insert(
                instance.into(),
                Saved {
                    group: self.group.clone(),
                    baseline: base,
                    last: desired,
                    previous: None,
                    timestamp: now(),
                    name: self.name.clone(),
                    token: recovery::next_token(),
                },
            );
        }
        book.dirty = true;
        Ok(Some(Change {
            channel: self,
            instance,
            expected: current,
        }))
    }

    #[cfg(test)]
    fn drive(
        &mut self,
        instance: &str,
        book: &mut Journal,
        limits: Option<Limits>,
        peak: Option<f32>,
    ) -> Result<(), String> {
        let change = self.stage(instance, book, limits, peak)?;
        book.commit(change)
    }
}

struct Binding {
    channel: Channel<ISimpleAudioVolume>,
    source: String,
    output: usize,
    index: usize,
}

pub struct Mixer {
    generation: Option<u64>,
    bindings: HashMap<String, Binding>,
    journal: Option<Journal>,
    warning: Option<String>,
}

impl Mixer {
    pub fn new(state_dir: &Path) -> Self {
        let journal = Journal::open(state_dir);
        let warning = journal.as_ref().err().map(|e| {
            format!(
                "Ducking disabled. Cannot read volumes.json ({e}). Quit cDuck, check the file and folder permissions, then reopen cDuck."
            )
        });
        Self {
            generation: None,
            bindings: HashMap::new(),
            journal: journal.ok(),
            warning,
        }
    }

    pub fn warning(&self) -> Option<String> {
        self.warning.clone()
    }

    // Match only current bindings. A disconnected session may still have
    // recovery data, but must not be attributed to an unrelated live slider.
    pub fn original_levels(&self) -> HashMap<(usize, usize), f32> {
        self.bindings
            .iter()
            .filter_map(|(id, binding)| {
                let saved = self.journal.as_ref()?.saved.get(id)?;
                Some(((binding.output, binding.index), saved.baseline))
            })
            .collect()
    }

    pub fn apply(&mut self, monitor: &Monitor, plan: &HashMap<String, Limits>) {
        if self.generation != Some(monitor.generation) {
            self.refresh(monitor);
        }
        let Some(book) = self.journal.as_mut() else {
            return;
        };
        let mut ended = Vec::new();
        let mut changes = Vec::new();
        for (instance, binding) in &mut self.bindings {
            let meter = monitor
                .playback
                .get(binding.output)
                .and_then(|device| device.sessions.as_ref().ok())
                .and_then(|sessions| sessions.get(binding.index))
                .filter(|m| m.id == binding.source);
            let limits = meter.and_then(|m| plan.get(&m.id)).copied();
            // A fade can finish before the next discovery scan. Once the
            // process exits, preserve the last level it could have inherited.
            if (limits.is_some() || book.saved.contains_key(instance))
                && meter.is_none_or(|m| m.playback_ended())
            {
                binding.channel.disconnect(instance, book);
                ended.push(instance.clone());
                continue;
            }
            // The display peak can include audio from before this duck began.
            match binding
                .channel
                .stage(instance, book, limits, meter.and_then(|m| m.latest))
            {
                Ok(Some(change)) => changes.push(change),
                Ok(None) => {}
                Err(error) => self.warning = Some(format!("{} volume: {error}", binding.source)),
            }
        }
        if let Err(error) = book.commit(changes) {
            self.warning = Some(error);
        }
        for id in ended {
            self.bindings.remove(&id);
        }
    }

    fn refresh(&mut self, monitor: &Monitor) {
        let Some(book) = self.journal.as_mut() else {
            return;
        };
        self.generation = Some(monitor.generation);
        self.warning = None;
        let mut old = std::mem::take(&mut self.bindings);
        for (output, device) in monitor.playback.iter().enumerate() {
            let Ok(sessions) = &device.sessions else {
                continue;
            };
            for (index, meter) in sessions.iter().enumerate() {
                let Some(session) = &meter.session else {
                    continue;
                };
                if meter.id.is_empty() || meter.playback_ended() {
                    continue;
                }
                // SAFETY: Both IDs are COM-allocated, NUL-terminated strings.
                let (instance, group) = unsafe {
                    (
                        take_id(session.GetSessionInstanceIdentifier()),
                        take_id(session.GetSessionIdentifier()),
                    )
                };
                let (Some(instance), Ok(volume)) = (instance, session.cast::<ISimpleAudioVolume>())
                else {
                    self.warning = Some(format!("Cannot control volume for {}", meter.id));
                    continue;
                };
                let gate = old
                    .remove(&instance)
                    .map(|b| b.channel.gate)
                    .unwrap_or_default();
                let channel = Channel {
                    volume,
                    group: group.unwrap_or_default(),
                    name: meter.name.clone(),
                    gate,
                };
                self.bindings.insert(
                    instance,
                    Binding {
                        channel,
                        source: meter.id.clone(),
                        output,
                        index,
                    },
                );
            }
        }
        for (id, stale) in old {
            stale.channel.disconnect(&id, book);
        }
        // Windows can carry a session level into another instance. Only match
        // an unambiguous successor, and only on an exact level match.
        let live: HashSet<_> = self.bindings.keys().cloned().collect();
        let before = book.saved.len();
        let time = now();
        book.saved.retain(|id, entry| {
            live.contains(id) || time.abs_diff(entry.timestamp) < RECOVERY_SECONDS
        });
        book.dirty |= before != book.saved.len();
        let mut counts = HashMap::new();
        for binding in self.bindings.values() {
            *counts
                .entry(binding.channel.group.clone())
                .or_insert(0_usize) += 1;
        }
        for (id, binding) in &mut self.bindings {
            let channel = &mut binding.channel;
            let only_session = counts.get(&channel.group) == Some(&1);
            if let Err(error) = channel.reconnect(id, book, &live, only_session) {
                self.warning = Some(format!(
                    "Could not check the returning app's volume: {error}"
                ));
            } else if matches!(channel.gate, Gate::Pending) {
                let app = binding.source.trim_start_matches("app:");
                self.warning = Some(format!(
                    "Multiple sessions match {app}. Check its volume in the Windows mixer."
                ));
            }
        }
    }
}

impl Drop for Mixer {
    fn drop(&mut self) {
        if let Some(book) = &mut self.journal {
            for (id, binding) in &mut self.bindings {
                let _ = binding.channel.restore(id, book);
            }
            let _ = book.flush();
        }
    }
}

// SAFETY: Takes ownership of an allocated string returned by a session ID query.
unsafe fn take_id(value: windows::core::Result<PWSTR>) -> Option<String> {
    let ptr = value.ok()?;
    if ptr.is_null() {
        return None;
    }
    let text = unsafe { ptr.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(ptr.0.cast())) };
    text.filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use windows::core::GUID;

    impl Volume for Cell<f32> {
        fn read(&self) -> windows::core::Result<f32> {
            Ok(self.get())
        }
        fn write(&self, level: f32) -> windows::core::Result<()> {
            self.set(level);
            Ok(())
        }
    }

    pub(super) const DUCK: Limits = Limits {
        reduction: 0.6,
        min: 0.0,
        max: 1.0,
        threshold_db: -80,
    };

    pub(super) fn channel() -> Channel<Cell<f32>> {
        Channel {
            volume: Cell::new(0.8),
            group: "app".into(),
            name: "Game.exe".into(),
            gate: Gate::Waiting,
        }
    }

    fn opening(level: f32) -> Channel<Cell<f32>> {
        Channel {
            volume: Cell::new(level),
            gate: Gate::default(),
            ..channel()
        }
    }

    pub(super) fn scratch() -> Journal {
        Journal {
            path: std::env::temp_dir().join(format!("cduck-{:?}.json", GUID::new().unwrap())),
            saved: BTreeMap::new(),
            dirty: false,
        }
    }

    #[test]
    fn repeated_steps_use_each_sessions_baseline() {
        let mut a = channel();
        let mut b = channel();
        b.volume.set(0.2);
        let mut book = scratch();
        for reduction in [0.1, 0.6, 0.6, 0.2] {
            let request = Some(Limits { reduction, ..DUCK });
            a.drive("A", &mut book, request, None).unwrap();
            b.drive("B", &mut book, request, None).unwrap();
            assert!(same(a.volume.get(), 0.8 * (1.0 - reduction)));
            assert!(same(b.volume.get(), 0.2 * (1.0 - reduction)));
        }
        a.drive("A", &mut book, None, None).unwrap();
        assert_eq!(a.volume.get(), 0.8);
        assert!(same(b.volume.get(), 0.16));
        b.restore("B", &mut book).unwrap();
        assert_eq!(b.volume.get(), 0.2);
        book.flush().unwrap();
        assert!(!book.path.exists());
    }

    #[test]
    fn floor_and_ceiling_cannot_amplify_audio() {
        let limits = Limits {
            min: 0.3,
            max: 0.35,
            ..DUCK
        };
        assert_eq!(limits.level(0.0), 0.0);
        assert_eq!(limits.level(0.1), 0.1);
        assert_eq!(limits.level(0.6), 0.3);
        assert_eq!(limits.level(1.0), 0.35);
    }

    #[test]
    fn manual_slider_change_overrides_current_event() {
        let mut app = channel();
        let mut book = scratch();
        app.drive("A", &mut book, Some(DUCK), None).unwrap();
        app.volume.set(0.45);
        let release = Limits {
            reduction: 0.25,
            ..DUCK
        };
        for _ in 0..2 {
            app.drive("A", &mut book, Some(release), None).unwrap();
            assert_eq!(app.volume.get(), 0.45);
        }
        app.restore("A", &mut book).unwrap();
        app.drive("A", &mut book, Some(DUCK), None).unwrap();
        assert!(same(app.volume.get(), 0.18));
        app.volume.set(0.0);
        app.restore("A", &mut book).unwrap();
        assert_eq!(app.volume.get(), 0.0);
        book.flush().unwrap();
    }

    #[test]
    fn threshold_is_latched_until_release() {
        let mut app = channel();
        let mut book = scratch();
        let limits = Some(Limits {
            threshold_db: -20,
            ..DUCK
        });
        app.drive("A", &mut book, limits, Some(0.05)).unwrap();
        assert_eq!(app.volume.get(), 0.8);
        app.drive("A", &mut book, limits, Some(0.2)).unwrap();
        app.drive("A", &mut book, limits, Some(0.0)).unwrap();
        assert!(same(app.volume.get(), 0.32));
        app.restore("A", &mut book).unwrap();
        app.drive("A", &mut book, limits, Some(0.0)).unwrap();
        assert_eq!(app.volume.get(), 0.8);
        app.drive("A", &mut book, limits, None).unwrap();
        assert_eq!(app.volume.get(), 0.8);
        book.flush().unwrap();
    }

    #[test]
    fn close_and_reopen_during_a_duck_never_stacks_the_reduction() {
        let mut book = scratch();
        let mut app = channel();
        app.volume.set(1.0);
        let duck = Some(Limits {
            reduction: 0.8,
            ..DUCK
        });
        app.drive("first", &mut book, duck, None).unwrap();
        let mut previous = "first";
        for id in ["second", "third", "fourth"] {
            // Simulate Windows copying the slider before cDuck learns about
            // the exit. The old handle still accepts writes independently.
            let mut next = opening(app.volume.get());
            app.disconnect(previous, &mut book);
            assert_eq!(app.volume.get(), 1.0);
            next.reconnect(id, &mut book, &HashSet::new(), true)
                .unwrap();
            assert!(same(next.volume.get(), 0.2));
            next.drive(id, &mut book, duck, None).unwrap();
            assert!(same(next.volume.get(), 0.2));
            assert_eq!(book.saved.len(), 1);
            previous = id;
            app = next;
        }
        app.drive(previous, &mut book, None, None).unwrap();
        assert_eq!(app.volume.get(), 1.0);
        book.flush().unwrap();
        assert!(!book.path.exists());
    }

    #[test]
    fn closing_mid_fade_recovers_the_original_after_a_controller_restart() {
        let dir = std::env::temp_dir().join(format!("cduck-restart-{:?}", GUID::new().unwrap()));
        let mut book = Journal::open(&dir).unwrap();
        let mut app = channel();
        app.drive("old", &mut book, Some(DUCK), None).unwrap();
        app.drive(
            "old",
            &mut book,
            Some(Limits {
                reduction: 0.25,
                ..DUCK
            }),
            None,
        )
        .unwrap();
        let inherited = app.volume.get();
        app.disconnect("old", &mut book);
        book.flush().unwrap();
        drop(book);
        let mut book = Journal::open(&dir).unwrap();
        let mut other = opening(inherited);
        other.group = "different".into();
        other
            .reconnect("other", &mut book, &HashSet::new(), true)
            .unwrap();
        assert!(book.saved.contains_key("old"));
        assert!(same(other.volume.get(), 0.6));
        let mut next = opening(inherited);
        next.reconnect("new", &mut book, &HashSet::new(), true)
            .unwrap();
        next.drive("new", &mut book, None, None).unwrap();
        assert_eq!(next.volume.get(), 0.8);
        book.flush().unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn changed_volume_on_reopen_supersedes_the_old_baseline() {
        let mut book = scratch();
        let mut old = channel();
        old.drive("old", &mut book, Some(DUCK), None).unwrap();
        old.disconnect("old", &mut book);
        let mut app = opening(0.45);
        app.reconnect("new", &mut book, &HashSet::new(), true)
            .unwrap();
        assert!(book.saved.is_empty());
        app.drive("new", &mut book, Some(DUCK), None).unwrap();
        assert!(same(app.volume.get(), 0.18));
        app.restore("new", &mut book).unwrap();
        assert_eq!(app.volume.get(), 0.45);
        book.flush().unwrap();
    }

    #[test]
    fn manual_change_before_closing_is_left_alone() {
        let mut book = scratch();
        let mut app = channel();
        app.drive("old", &mut book, Some(DUCK), None).unwrap();
        app.volume.set(0.25);
        app.disconnect("old", &mut book);
        assert_eq!(app.volume.get(), 0.25);
        assert!(book.saved.is_empty());
        book.flush().unwrap();
    }

    #[test]
    fn a_sibling_that_was_already_open_cannot_claim_a_matching_volume() {
        let mut book = scratch();
        let mut old = channel();
        old.drive("old", &mut book, Some(DUCK), None).unwrap();
        let mut other = opening(old.volume.get());
        let live = HashSet::from(["old".to_owned(), "other".to_owned()]);
        other.reconnect("other", &mut book, &live, false).unwrap();
        assert!(matches!(other.gate, Gate::Waiting));
        old.disconnect("old", &mut book);
        other
            .reconnect("other", &mut book, &HashSet::new(), true)
            .unwrap();
        other.drive("other", &mut book, None, None).unwrap();
        assert!(same(other.volume.get(), 0.32));
        assert!(book.saved.contains_key("old"));
        book.forget("old");
        book.flush().unwrap();
    }

    #[test]
    fn same_instance_with_an_already_restored_slider_can_be_ducked_again() {
        let mut book = scratch();
        let mut old = channel();
        old.drive("same", &mut book, Some(DUCK), None).unwrap();
        old.disconnect("same", &mut book);
        let mut back = opening(old.volume.get());
        back.reconnect("same", &mut book, &HashSet::new(), true)
            .unwrap();
        back.drive("same", &mut book, Some(DUCK), None).unwrap();
        assert!(same(back.volume.get(), 0.32));
        back.drive("same", &mut book, None, None).unwrap();
        assert_eq!(back.volume.get(), 0.8);
        book.flush().unwrap();
    }

    #[test]
    fn two_live_replacements_wait_until_the_owner_is_clear() {
        let mut book = scratch();
        let mut old = channel();
        old.drive("old", &mut book, Some(DUCK), None).unwrap();
        let mut next = opening(old.volume.get());
        old.disconnect("old", &mut book);
        next.reconnect("new", &mut book, &HashSet::new(), false)
            .unwrap();
        next.drive("new", &mut book, Some(DUCK), None).unwrap();
        assert!(same(next.volume.get(), 0.32));
        assert!(book.saved.contains_key("old"));
        next.reconnect("new", &mut book, &HashSet::new(), true)
            .unwrap();
        let threshold = Limits {
            threshold_db: -20,
            ..DUCK
        };
        next.drive("new", &mut book, Some(threshold), Some(0.01))
            .unwrap();
        assert_eq!(next.volume.get(), 0.8);
        book.flush().unwrap();
    }

    #[test]
    fn never_guess_between_two_previous_sessions_of_one_app() {
        let mut first = channel();
        let mut second = channel();
        let mut book = scratch();
        first.drive("one", &mut book, Some(DUCK), None).unwrap();
        second.drive("two", &mut book, Some(DUCK), None).unwrap();
        let mut third = opening(first.volume.get());
        third
            .reconnect("three", &mut book, &HashSet::new(), true)
            .unwrap();
        third.drive("three", &mut book, Some(DUCK), None).unwrap();
        assert!(same(third.volume.get(), 0.32));
        assert!(!book.saved.contains_key("three"));
        first.restore("one", &mut book).unwrap();
        second.restore("two", &mut book).unwrap();
        book.flush().unwrap();
    }

    #[test]
    fn failed_baseline_save_does_not_change_the_volume() {
        let mut app = channel();
        let mut book = scratch();
        let blocker = book.path.clone();
        fs::write(&blocker, []).unwrap();
        book.path = blocker.join("volumes.json");
        let result = app.drive("test", &mut book, Some(DUCK), None);
        fs::remove_file(blocker).unwrap();
        assert!(result.is_err());
        assert!(book.saved.is_empty());
        assert_eq!(app.volume.get(), 0.8);
    }

    #[test]
    #[ignore = "uses a private, empty Windows playback session on the default output"]
    fn isolated_windows_session() {
        use windows::Win32::{
            Media::Audio::{
                IAudioSessionManager, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
            },
            System::Com::{CLSCTX_ALL, CoCreateInstance},
        };
        windows::core::init_mta().unwrap();
        let guid = GUID::new().unwrap();
        // SAFETY: A new GUID and false cross-process flag open a private
        // session with no audio streams. No existing app or device is changed.
        let volume = unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let output = devices.GetDefaultAudioEndpoint(eRender, eConsole).unwrap();
            let manager: IAudioSessionManager = output.Activate(CLSCTX_ALL, None).unwrap();
            manager.GetSimpleAudioVolume(Some(&guid), 0).unwrap()
        };
        let base = volume.read().unwrap();
        let mut book = scratch();
        let mut channel = Channel {
            group: "private".into(),
            name: "test.exe".into(),
            volume: volume.clone(),
            gate: Gate::Waiting,
        };
        assert!(base > 0.0);
        channel.drive("test", &mut book, Some(DUCK), None).unwrap();
        let lowered = volume.read().unwrap();
        let mut bindings = HashMap::new();
        bindings.insert(
            "test".into(),
            Binding {
                channel,
                output: 0,
                index: 0,
                source: "private".into(),
            },
        );
        drop(Mixer {
            bindings,
            journal: Some(book),
            generation: None,
            warning: None,
        });
        assert!(same(lowered, base * 0.4));
        assert!(same(volume.read().unwrap(), base));
    }
}
