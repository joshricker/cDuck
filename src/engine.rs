use crate::{
    audio::Monitor,
    config::{Curve, Mode, Profile},
    mixer::{Limits, Mixer},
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
    fade: Fade,
    plan: HashMap<String, Limits>,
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
                    "A copy of cDuck is already controlling audio.",
                ));
            }
            lease
        };
        Ok(Self {
            mixer: Mixer::new(dir),
            _lease: lease,
            fade: Fade::default(),
            plan: HashMap::new(),
        })
    }

    pub fn reset(&mut self, monitor: &Monitor) {
        self.fade = Fade::default();
        self.plan.clear();
        self.mixer.apply(monitor, &self.plan);
    }

    pub fn tick(
        &mut self,
        profile: &Profile,
        monitor: &Monitor,
        firing: &[String],
        now: Instant,
        testing: bool,
    ) -> f32 {
        let requested = if testing {
            profile.reduction
        } else {
            strongest(profile, firing)
        };
        let level = self.fade.tick(profile, requested, now);
        self.plan.clear();
        if level > 0.0 {
            for meter in monitor.sources() {
                if let Some(limits) = target_limits(profile, &meter.id, level) {
                    self.plan.insert(meter.id.clone(), limits);
                }
            }
        }
        self.mixer.apply(monitor, &self.plan);
        level
    }

    pub fn warning(&self) -> Option<String> {
        self.mixer.warning()
    }
}

fn strongest(profile: &Profile, firing: &[String]) -> u32 {
    profile
        .triggers
        .iter()
        .filter(|t| t.enabled && firing.contains(&t.id))
        .map(|t| t.reduction.unwrap_or(profile.reduction))
        .max()
        .unwrap_or(0)
}

fn target_limits(p: &Profile, id: &str, reduction: f32) -> Option<Limits> {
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
    let strength = if p.reduction == 0 {
        1.0
    } else {
        (reduction * 100.0 / p.reduction as f32).min(1.0)
    };
    Some(Limits {
        reduction,
        min: min as f32 / 100.0,
        max: 1.0 - (1.0 - max as f32 / 100.0) * strength,
        threshold_db,
    })
}

#[derive(Default)]
struct Fade {
    from: f32,
    goal: f32,
    start: Option<Instant>,
    last_signal: Option<Instant>,
}

impl Fade {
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
    fn overlap_uses_deepest_trigger_then_waits_for_everyone_to_stop() {
        let mut p = Settings::default().profiles.remove(0);
        p.triggers[0].reduction = Some(75);
        let discord = p.triggers[0].id.clone();
        let mic = p.triggers[1].id.clone();
        assert_eq!(strongest(&p, &[mic.clone(), discord]), 75);
        assert_eq!(strongest(&p, &[mic]), 60);
        assert_eq!(strongest(&p, &[]), 0);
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
        assert!(target_limits(&p, game, 0.6).is_some());
        p.exclusions.push(Source {
            id: "system".into(),
            name: "Sounds".into(),
        });
        for mode in [Mode::All, Mode::Selected] {
            p.mode = mode;
            for id in ["app:discord.exe", "input:default", "system", ""] {
                assert!(target_limits(&p, id, 0.6).is_none());
            }
        }
        assert!(target_limits(&p, game, 0.6).is_none());
        p.targets.push(Target {
            id: game.into(),
            name: game.into(),
            min: 10,
            max: 80,
            enabled: true,
            threshold_db: -30,
        });
        assert_eq!(target_limits(&p, game, 0.6).unwrap().threshold_db, -30);
        p.targets[0].enabled = false;
        assert!(target_limits(&p, game, 0.6).is_none());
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
