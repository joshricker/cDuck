// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

use crate::{
    audio::Monitor,
    config::{DEFAULT_INPUT, Profile, Trigger},
};
use std::time::{Duration, Instant};

// One gate per selection, regardless of how many Windows sessions it currently has.
#[derive(Default)]
struct Gate {
    smoothed: f32,
    sampled: bool,
    above_since: Option<Instant>,
    confirmed: bool,
}

impl Gate {
    fn update(
        &mut self,
        trigger: &Trigger,
        peak: Option<f32>,
        dt: Duration,
        now: Instant,
        confirm_ms: u32,
    ) -> bool {
        let Some(peak) = peak.filter(|_| trigger.enabled) else {
            *self = Self::default();
            return false;
        };
        self.sampled = true;
        let weight = if trigger.smoothing_ms == 0 {
            1.0
        } else {
            1.0 - (-dt.as_secs_f32() * 1000.0 / trigger.smoothing_ms as f32).exp()
        };
        self.smoothed += (peak - self.smoothed) * weight;
        let threshold = 10_f32.powf((trigger.threshold_db - trigger.gain_db) as f32 / 20.0);
        // Until a loud sample confirms the trigger, a quiet sample always
        // cancels it, even if polling was delayed past the confirmation time.
        let confirm = Duration::from_millis(confirm_ms.into());
        if self.smoothed < threshold || (!self.confirmed && peak < threshold) {
            self.above_since = None;
            self.confirmed = false;
            return false;
        }
        let start = *self.above_since.get_or_insert(now);
        self.confirmed = now.duration_since(start) >= confirm;
        self.confirmed
    }
}

#[derive(Default)]
pub struct Detector {
    gates: Vec<Gate>,
    last: Option<Instant>,
    pub firing: Vec<String>,
}

fn peak_for<'a>(
    id: &str,
    default: &str,
    readings: impl Iterator<Item = (&'a str, Option<f32>)>,
) -> Option<f32> {
    let key = if id == DEFAULT_INPUT { default } else { id };
    readings
        .filter(|(source, _)| *source == key && !key.is_empty())
        .filter_map(|(_, level)| level)
        .reduce(f32::max)
}

impl Detector {
    // Diagnostics need the actual gate level, not the peak of an entire
    // display frame. An absent sample is different from a silent stream.
    pub fn level_db(&self, index: usize, trigger: &Trigger) -> Option<f32> {
        let gate = self.gates.get(index).filter(|g| g.sampled)?;
        Some((20.0 * gate.smoothed.log10() + trigger.gain_db as f32).max(-80.0))
    }

    pub fn tick(&mut self, profile: &Profile, monitor: &Monitor, now: Instant) {
        let dt = self
            .last
            .replace(now)
            .map(|previous| now.duration_since(previous))
            .unwrap_or(Duration::from_millis(10));
        self.gates
            .resize_with(profile.triggers.len(), Gate::default);
        self.firing.clear();
        for (trigger, gate) in profile.triggers.iter().zip(&mut self.gates) {
            let readings = monitor.sources().map(|m| {
                let matches = trigger.id == m.id
                    || (trigger.id == DEFAULT_INPUT && m.id == monitor.default_input);
                let level = m.latest.map(|value| {
                    if matches && value > 0.0 && m.muted() {
                        0.0
                    } else {
                        value
                    }
                });
                (m.id.as_str(), level)
            });
            let peak = peak_for(&trigger.id, &monitor.default_input, readings);
            if gate.update(trigger, peak, dt, now, profile.confirm_ms) {
                self.firing.push(trigger.id.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;

    #[test]
    fn rediscovery_uses_the_loudest_matching_session_without_a_pid() {
        let id = "app:discord.exe";
        let before = [
            (id, Some(0.05)),
            (id, Some(0.6)),
            ("app:game.exe", Some(0.9)),
        ];
        assert_eq!(peak_for(id, "", before.into_iter()), Some(0.6));
        assert_eq!(peak_for(id, "", std::iter::empty()), None);
        assert_eq!(peak_for(id, "", [(id, Some(0.3))].into_iter()), Some(0.3));
    }

    #[test]
    fn default_mic_follows_role_and_explicit_mic_stays_pinned() {
        let inputs = [("input:a", Some(0.2)), ("input:b", Some(0.7))];
        assert_eq!(
            peak_for(DEFAULT_INPUT, "input:b", inputs.into_iter()),
            Some(0.7)
        );
        assert_eq!(
            peak_for("input:a", "input:b", inputs.into_iter()),
            Some(0.2)
        );
        assert_eq!(peak_for(DEFAULT_INPUT, "", inputs.into_iter()), None);
    }

    #[test]
    fn delayed_quiet_sample_cannot_confirm_a_click() {
        let mut gate = Gate::default();
        let t = Settings::default().profile().triggers[0].clone();
        let start = Instant::now();
        let ms = Duration::from_millis;
        assert!(!gate.update(&t, Some(1.0), ms(15), start, 40));
        assert!(!gate.update(&t, Some(0.0), ms(45), start + ms(45), 40));
        assert!(!gate.update(&t, Some(1.0), ms(15), start + ms(60), 40));
        assert!(gate.update(&t, Some(1.0), ms(40), start + ms(100), 40));
        // Once confirmed, normal smoothing still bridges brief gaps.
        assert!(gate.update(&t, Some(0.0), ms(15), start + ms(115), 40));
    }

    #[test]
    fn short_click_and_disconnected_trigger_do_not_fire() {
        let mut gate = Gate::default();
        let t = Settings::default().profile().triggers[0].clone();
        let start = Instant::now();
        let dt = Duration::from_millis(10);
        assert!(!gate.update(&t, Some(1.0), dt, start, 40));
        assert!(!gate.update(&t, Some(0.0), dt, start + dt, 40));
        assert!(!gate.update(&t, Some(1.0), dt, start + dt * 2, 40));
        assert!(gate.update(&t, Some(1.0), dt, start + dt * 6, 40));
        assert!(!gate.update(&t, None, dt, start + dt * 7, 40));
        assert!(!gate.update(&t, Some(1.0), dt, start + dt * 8, 40));
    }
}
