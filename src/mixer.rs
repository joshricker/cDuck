//! Per-session playback control. All COM handles stay on the audio thread.
//! Only the owning thread may drive the mixer or hold its recovery file.

use crate::audio::Monitor;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use windows::{
    Win32::{Media::Audio::ISimpleAudioVolume, System::Com::CoTaskMemFree},
    core::{Interface, PWSTR},
};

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
    #[default]
    Waiting,
    Latched,
    Manual,
}

struct Channel<V> {
    volume: V,
    group: String,
    gate: Gate,
}

// Windows persists app volumes. Recover only settings we can still identify
// as our own. If the user touched the slider, their choice takes precedence.
#[derive(Serialize, Deserialize)]
struct Saved {
    group: String,
    baseline: f32,
    last: f32,
    timestamp: u64,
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
            (0.0..=1.0).contains(&entry.baseline)
                && (0.0..entry.baseline).contains(&entry.last)
                && now().abs_diff(entry.timestamp) < 7 * 86400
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

    fn adopt_orphan(&mut self, new_id: &str, group: &str, level: f32) {
        let mut candidates = self.saved.iter().filter(|(_, entry)| entry.group == group);
        if let Some((old, entry)) = candidates.next()
            && same(level, entry.last)
            && candidates.next().is_none()
        {
            let key = old.clone();
            if let Some(saved) = self.saved.remove(&key) {
                self.saved.insert(new_id.to_owned(), saved);
                self.dirty = true;
            }
        }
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
            if let Some(dir) = self.path.parent() {
                fs::create_dir_all(dir)?;
            }
            let temp = self.path.with_extension("tmp");
            fs::write(&temp, serde_json::to_vec(&self.saved)?)?;
            fs::rename(temp, &self.path)?;
        }
        self.dirty = false;
        Ok(())
    }
}

impl<V: Volume> Channel<V> {
    fn restore(&mut self, instance: &str, book: &mut Journal) -> windows::core::Result<()> {
        self.gate = Gate::Waiting;
        if let Some(saved) = book.saved.get(instance) {
            if same(self.volume.read()?, saved.last) {
                self.volume.write(saved.baseline)?;
            }
            book.forget(instance);
        }
        Ok(())
    }

    fn drive(
        &mut self,
        instance: &str,
        book: &mut Journal,
        limits: Option<Limits>,
        peak: Option<f32>,
    ) -> Result<(), String> {
        let Some(limits) = limits.filter(|l| {
            l.reduction.is_finite() && l.reduction > 0.0 && l.min.is_finite() && l.max.is_finite()
        }) else {
            return self.restore(instance, book).map_err(|e| e.to_string());
        };
        if matches!(self.gate, Gate::Manual) {
            return Ok(());
        }
        if matches!(self.gate, Gate::Waiting) {
            if limits.threshold_db > -80
                && peak.is_none_or(|p| p < 10.0_f32.powf(limits.threshold_db as f32 / 20.0))
            {
                return Ok(());
            }
            self.gate = Gate::Latched;
        }
        let previous = book.saved.get(instance);
        // During a steady hold there is no reason to poll the volume control.
        if previous.is_some_and(|s| same(limits.level(s.baseline), s.last)) {
            return Ok(());
        }
        let current = self.volume.read().map_err(|e| e.to_string())?;
        if !(0.0..=1.0).contains(&current) {
            return Err("Invalid volume reported by Windows".into());
        }
        if previous.is_some_and(|s| !same(current, s.last)) {
            book.forget(instance);
            self.gate = Gate::Manual;
            return Ok(());
        }
        let base = previous.map_or(current, |s| s.baseline);
        let desired = limits.level(base);
        if same(desired, current) {
            return Ok(());
        }
        if same(desired, base) {
            return self.restore(instance, book).map_err(|e| e.to_string());
        }
        if previous.is_none() {
            book.saved.insert(
                instance.into(),
                Saved {
                    group: self.group.clone(),
                    baseline: base,
                    last: desired,
                    timestamp: now(),
                },
            );
            // Save the baseline before the first write. Fail closed if storage
            // is unavailable. Later fade steps share one flush per frame.
            book.dirty = true;
            if let Err(error) = book.flush() {
                book.forget(instance);
                return Err(format!("Cannot save original volume: {error}"));
            }
            if let Err(error) = self.volume.write(desired) {
                book.forget(instance);
                return Err(error.to_string());
            }
        } else {
            self.volume.write(desired).map_err(|e| e.to_string())?;
            if let Some(saved) = book.saved.get_mut(instance) {
                saved.last = desired;
                saved.timestamp = now();
                book.dirty = true;
            }
        }
        Ok(())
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
        let warning = journal
            .as_ref()
            .err()
            .map(|e| format!("Ducking disabled. Cannot read original volumes: {e}"));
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

    pub fn apply(&mut self, monitor: &Monitor, plan: &HashMap<String, Limits>) {
        if self.generation != Some(monitor.generation) {
            self.refresh(monitor);
        }
        let Some(book) = self.journal.as_mut() else {
            return;
        };
        for (instance, binding) in &mut self.bindings {
            let meter = monitor
                .playback
                .get(binding.output)
                .and_then(|device| device.sessions.as_ref().ok())
                .and_then(|sessions| sessions.get(binding.index))
                .filter(|m| m.id == binding.source);
            let limits = meter.and_then(|m| plan.get(&m.id)).copied();
            // The display peak can include audio from before this duck began.
            if let Err(error) =
                binding
                    .channel
                    .drive(instance, book, limits, meter.and_then(|m| m.latest))
            {
                self.warning = Some(format!("{} volume: {error}", binding.source));
            }
        }
        if let Err(error) = book.flush() {
            self.warning = Some(format!("Volume recovery unavailable: {error}"));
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
                if meter.id.is_empty() {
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
        for (id, mut stale) in old {
            if let Err(error) = stale.channel.restore(&id, book) {
                self.warning = Some(format!("Waiting to restore a disconnected app: {error}"));
            }
        }
        // Windows can carry a session level into another instance. Only match
        // an unambiguous successor, and only on an exact level match.
        if book.saved.is_empty() {
            return;
        }
        let mut counts = HashMap::new();
        for binding in self.bindings.values() {
            *counts
                .entry(binding.channel.group.clone())
                .or_insert(0_usize) += 1;
        }
        for (id, binding) in &mut self.bindings {
            let channel = &mut binding.channel;
            if !matches!(channel.gate, Gate::Waiting) {
                continue;
            }
            if !book.saved.contains_key(id)
                && !channel.group.is_empty()
                && counts.get(&channel.group) == Some(&1)
                && let Ok(level) = channel.volume.read()
            {
                book.adopt_orphan(id, &channel.group, level);
            }
            if let Err(error) = channel.restore(id, book) {
                self.warning = Some(format!("Could not restore volume: {error}"));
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

    const DUCK: Limits = Limits {
        reduction: 0.6,
        min: 0.0,
        max: 1.0,
        threshold_db: -80,
    };

    fn channel() -> Channel<Cell<f32>> {
        Channel {
            volume: Cell::new(0.8),
            group: "app".into(),
            gate: Gate::Waiting,
        }
    }

    fn scratch() -> Journal {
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
    fn saved_level_only_follows_a_matching_replacement() {
        let mut app = channel();
        let mut book = scratch();
        app.drive("old", &mut book, Some(DUCK), None).unwrap();
        book.saved = serde_json::from_slice(&fs::read(&book.path).unwrap()).unwrap();
        book.adopt_orphan("new", "elsewhere", app.volume.get());
        book.adopt_orphan("new", "app", 0.7);
        assert!(book.saved.contains_key("old"));
        book.adopt_orphan("new", "app", app.volume.get());
        app.restore("new", &mut book).unwrap();
        assert_eq!(app.volume.get(), 0.8);
        assert!(book.saved.is_empty());
        book.flush().unwrap();
    }

    #[test]
    fn never_guess_between_two_previous_sessions_of_one_app() {
        let mut first = channel();
        let mut second = channel();
        let mut book = scratch();
        first.drive("one", &mut book, Some(DUCK), None).unwrap();
        second.drive("two", &mut book, Some(DUCK), None).unwrap();
        book.adopt_orphan("three", "app", first.volume.get());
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
