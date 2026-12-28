// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

use crate::{
    audio::Monitor,
    config::{Curve, Mode, Profile},
    mixer::{Limits, Mixer, RecoveryEntry},
};
use std::{collections::HashMap, io, path::Path, time::Instant};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE},
        System::Threading::CreateMutexW,
    },
    core::{Owned, w},
};

// Only one controller per Windows login session may own the mixer sliders.
// The read-only meters can run alongside it.
pub struct Controller {
    mixer: Mixer,
    _lease: Owned<HANDLE>,
    fades: Fades,
    plan: HashMap<String, Limits>,
    idle_generation: Option<u64>,
}

impl Controller {
    pub fn new(dir: &Path) -> io::Result<Self> {
        // SAFETY: Windows supplies the handle and Owned closes it after Mixer
        // has restored the volumes. We only need the name, not mutex ownership.
        let lease = unsafe {
            let handle = CreateMutexW(None, false, w!("Local\\cDuck.AudioController"))
                .map_err(io::Error::other)?;
            let exists = GetLastError() == ERROR_ALREADY_EXISTS;
            let lease = Owned::new(handle);
            if exists {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "cDuck is already controlling audio. Quit the tray copy or press Q in the running --duck console, then try again.",
                ));
            }
            lease
        };
        Ok(Self {
            mixer: Mixer::new(dir),
            _lease: lease,
            fades: Fades::default(),
            plan: HashMap::new(),
            idle_generation: None,
        })
    }

    pub fn reset(&mut self, monitor: &Monitor) {
        self.idle_generation = None;
        self.fades = Fades::default();
        self.plan.clear();
        self.mixer.apply(monitor, &self.plan);
    }

    pub fn tick(
        &mut self,
        profile: &Profile,
        monitor: &Monitor,
        firing: &[String],
        now: Instant,
        manual: bool,
    ) -> f32 {
        let requested = strongest(profile, firing, manual);
        let (level, strength) = self.fades.tick(profile, requested, now);
        // Trigger detection and fade timing always run at full cadence. An
        // already-restored mixer needs no work until a new scan or signal.
        if level == 0.0 && self.idle_generation == Some(monitor.generation) {
            return level;
        }
        self.plan.clear();
        if level > 0.0 {
            for meter in monitor.sources() {
                if let Some(limits) = target_limits(profile, &meter.id, level, strength) {
                    self.plan.insert(meter.id.clone(), limits);
                }
            }
        }
        self.mixer.apply(monitor, &self.plan);
        // Never cache a failed restore or bypass a pending journal retry.
        self.idle_generation =
            (level == 0.0 && self.mixer.recovery_count() == 0 && self.mixer.warning().is_none())
                .then_some(monitor.generation);
        level
    }

    pub fn warning(&self) -> Option<String> {
        self.mixer.warning()
    }

    pub fn original_levels(&self) -> HashMap<(usize, usize), f32> {
        self.mixer.original_levels()
    }

    pub fn recovery_count(&self) -> usize {
        self.mixer.recovery_count()
    }

    pub fn recovery(&self, monitor: &Monitor) -> Option<Vec<RecoveryEntry>> {
        self.mixer.recovery(monitor)
    }

    pub fn restore_volume(&mut self, token: u64, monitor: &Monitor) -> Result<(), &'static str> {
        self.mixer.restore_volume(token, monitor)
    }

    pub fn phase(&self, level: f32, now: Instant) -> &'static str {
        self.fades.reduction.phase(level, now)
    }
}

fn strongest(profile: &Profile, firing: &[String], manual: bool) -> u32 {
    // A key press or a test skips audio confirmation, but must never turn
    // the volume back up while another trigger requests a deeper reduction.
    let audio = profile
        .triggers
        .iter()
        .filter(|t| t.enabled && firing.contains(&t.id))
        .map(|t| t.reduction.unwrap_or(profile.reduction))
        .max()
        .unwrap_or(0);
    if manual {
        audio.max(profile.reduction)
    } else {
        audio
    }
}

pub fn target_limits(p: &Profile, id: &str, reduction: f32, strength: f32) -> Option<Limits> {
    if !(id == "system" || id.starts_with("app:"))
        || p.triggers.iter().any(|s| s.id == id)
        || p.exclusions.iter().any(|s| s.id == id)
    {
        return None;
    }
    let target = p.targets.iter().find(|s| s.id == id);
    if target.is_some_and(|t| !t.enabled) || (p.mode == Mode::Selected && target.is_none()) {
        return None;
    }
    let (min, max, threshold_db) = target
        .map(|t| (t.min, t.max, t.threshold_db))
        .unwrap_or((0, 100, -80));
    Some(Limits {
        reduction,
        min: min as f32 / 100.0,
        max: 1.0 - (1.0 - max as f32 / 100.0) * strength,
        threshold_db,
    })
}

// A target ceiling applies in full even when a trigger overrides the depth.
// Keep it engaged while switching between triggers with different depths.
#[derive(Default)]
struct Fades {
    reduction: Fade,
    ceiling: Fade,
}

impl Fades {
    fn tick(&mut self, p: &Profile, requested: u32, now: Instant) -> (f32, f32) {
        let reduction = self.reduction.tick(p, requested, now);
        let strength = self
            .ceiling
            .tick(p, if requested > 0 { 100 } else { 0 }, now);
        (reduction, strength)
    }
}

#[derive(Default)]
struct Fade {
    from: f32,
    goal: f32,
    start: Option<Instant>,
    last_signal: Option<Instant>,
}

impl Fade {
    fn phase(&self, level: f32, now: Instant) -> &'static str {
        if level < self.goal {
            "attack"
        } else if level > self.goal {
            "release"
        } else if self.goal == 0.0 {
            "listening"
        } else if self.last_signal == Some(now) {
            "ducked"
        } else {
            "hold"
        }
    }

    fn value(&self, p: &Profile, now: Instant) -> f32 {
        let Some(start) = self.start else { return 0.0 };
        let duration = if self.goal > self.from {
            p.attack_ms
        } else {
            p.release_ms
        };
        if duration == 0 {
            return self.goal;
        }
        let t = now.duration_since(start).as_secs_f32() * 1000.0 / duration as f32;
        if t >= 1.0 {
            return self.goal;
        }
        let mix = match p.curve {
            Curve::Linear => t,
            Curve::Smooth => t * t * (3.0 - 2.0 * t),
            Curve::Fast => 1.0 - (1.0 - t).powi(3),
        };
        self.from + (self.goal - self.from) * mix
    }

    fn tick(&mut self, p: &Profile, requested: u32, now: Instant) -> f32 {
        if requested > 0 {
            self.last_signal = Some(now);
        } else if self
            .last_signal
            .is_some_and(|last| now.duration_since(last).as_millis() < p.hold_ms.into())
        {
            return self.value(p, now);
        }
        let goal = requested as f32 / 100.0;
        if self.goal != goal {
            // Reversing midway through release must start at the current gain.
            self.from = self.value(p, now);
            self.goal = goal;
            self.start = Some(now);
        }
        self.value(p, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Settings, Source, Target};
    use std::time::Duration;

    #[test]
    fn push_to_talk_skips_detection_delay_and_shares_hold_with_audio() {
        let mut profile = Settings::default().profiles.remove(0);
        profile.reduction = 60;
        profile.confirm_ms = 5000;
        profile.triggers[0].reduction = Some(75);
        let discord = std::slice::from_ref(&profile.triggers[0].id);
        let start = Instant::now();
        let mut fade = Fade::default();
        let mut at = |ms, signals: &[String], held| {
            let depth = strongest(&profile, signals, held);
            fade.tick(&profile, depth, start + Duration::from_millis(ms))
        };
        assert_eq!(at(0, &[], true), 0.0);
        assert_eq!(at(100, &[], true), 0.6);
        assert_eq!(at(6000, &[], true), 0.6);
        assert_eq!(at(6100, discord, true), 0.6);
        assert_eq!(at(6200, discord, true), 0.75);
        assert_eq!(at(7200, discord, false), 0.75);
        assert_eq!(at(7699, &[], false), 0.75);
        assert_eq!(at(7700, &[], false), 0.75);
        assert_eq!(at(8450, &[], false), 0.0);
    }

    #[test]
    fn overlap_uses_deepest_trigger_then_waits_for_everyone_to_stop() {
        let mut p = Settings::default().profiles.remove(0);
        p.reduction = 60;
        p.triggers[0].reduction = Some(75);
        let discord = p.triggers[0].id.clone();
        let mic = p.triggers[1].id.clone();
        assert_eq!(strongest(&p, &[mic.clone(), discord], false), 75);
        assert_eq!(strongest(&p, &[mic], false), 60);
        assert_eq!(strongest(&p, &[], false), 0);
        let mut fade = Fade::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(fade.tick(&p, 75, at(0)), 0.0);
        assert_eq!(fade.tick(&p, 75, at(100)), 0.75);
        assert_eq!(fade.tick(&p, 60, at(110)), 0.75);
        assert_eq!(fade.tick(&p, 60, at(900)), 0.60);
        assert_eq!(fade.tick(&p, 0, at(1399)), 0.60);
        assert_eq!(fade.tick(&p, 0, at(1400)), 0.60);
        assert!((fade.tick(&p, 75, at(1775)) - 0.30).abs() < 0.001);
        assert_eq!(fade.tick(&p, 0, at(2275)), 0.75);
        assert_eq!(fade.tick(&p, 0, at(3025)), 0.0);
    }

    #[test]
    fn exclusions_and_triggers_are_protected_in_both_modes() {
        let mut p = Settings::default().profiles.remove(0);
        let game = "app:game.exe";
        assert!(target_limits(&p, game, 0.6, 1.0).is_some());
        p.exclusions.push(Source {
            id: "system".into(),
            name: "Sounds".into(),
        });
        for mode in [Mode::All, Mode::Selected] {
            p.mode = mode;
            for id in ["app:discord.exe", "input:default", "system", ""] {
                assert!(target_limits(&p, id, 0.6, 1.0).is_none());
            }
        }
        assert!(target_limits(&p, game, 0.6, 1.0).is_none());
        p.targets.push(Target {
            id: game.into(),
            name: game.into(),
            min: 10,
            max: 80,
            enabled: true,
            threshold_db: -30,
        });
        assert_eq!(target_limits(&p, game, 0.6, 1.0).unwrap().threshold_db, -30);
        p.targets[0].enabled = false;
        assert!(target_limits(&p, game, 0.6, 1.0).is_none());
    }

    #[test]
    fn target_ceiling_fades_independently_of_trigger_depth() {
        let mut p = Settings::default().profiles.remove(0);
        p.triggers[0].reduction = Some(20);
        p.hold_ms = 0;
        p.targets.push(Target {
            id: "app:game.exe".into(),
            name: "Game".into(),
            min: 0,
            max: 30,
            enabled: true,
            threshold_db: -80,
        });
        let custom = strongest(&p, std::slice::from_ref(&p.triggers[0].id), false);
        let mut fades = Fades::default();
        let start = Instant::now();
        let mut check = |ms, requested, expected: f32| {
            let (level, strength) = fades.tick(&p, requested, start + Duration::from_millis(ms));
            let limits = target_limits(&p, "app:game.exe", level, strength).unwrap();
            assert!((limits.max - expected).abs() < 0.0001);
        };
        check(0, custom, 1.0);
        check(50, custom, 0.65);
        check(100, custom, 0.3);
        check(150, p.reduction, 0.3);
        check(250, custom, 0.3);
        check(1000, 0, 0.3);
        check(1375, 0, 0.65);
        check(1750, 0, 1.0);
    }

    #[test]
    fn diagnostics_follow_the_actual_fades_through_hold_and_reversal() {
        let mut p = Settings::default().profiles.remove(0);
        p.attack_ms = 100;
        p.hold_ms = 200;
        p.release_ms = 100;
        let start = Instant::now();
        let mut fade = Fade::default();
        let mut phase = |ms, requested| {
            let now = start + Duration::from_millis(ms);
            let level = fade.tick(&p, requested, now);
            fade.phase(level, now)
        };
        assert_eq!(phase(0, 0), "listening");
        assert_eq!(phase(10, 80), "attack");
        assert_eq!(phase(110, 80), "ducked");
        assert_eq!(phase(309, 0), "hold");
        assert_eq!(phase(310, 0), "release");
        assert_eq!(phase(360, 80), "attack");
        assert_eq!(phase(460, 80), "ducked");
        assert_eq!(phase(660, 0), "release");
        assert_eq!(phase(760, 0), "listening");
    }

    #[test]
    fn zero_length_fades_are_immediate() {
        let mut p = Settings::default().profiles.remove(0);
        p.attack_ms = 0;
        p.release_ms = 0;
        p.hold_ms = 0;
        let now = Instant::now();
        let mut fade = Fade::default();
        assert_eq!(fade.tick(&p, 50, now), 0.5);
        assert_eq!(fade.tick(&p, 0, now), 0.0);
    }
}
