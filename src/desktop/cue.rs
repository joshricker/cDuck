// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Short, local feedback for the global ducking shortcut.
mod voices;

use crate::config::SoundStyle;
use std::sync::OnceLock;
use voices::Pulse;
use windows::{
    Win32::Media::Audio::{PlaySoundA, SND_ASYNC, SND_MEMORY, SND_NODEFAULT, waveOutGetNumDevs},
    core::PCSTR,
};

const RATE: u32 = 48_000;
const SAMPLES_PER_MS: usize = RATE as usize / 1000;
const UNAVAILABLE: &str = "Shortcut sound unavailable. Check your Windows output device.";

struct Pair {
    voice: fn(Pulse, f64, f64) -> f64,
    lengths_ms: [usize; 4],
    gains: [f64; 2],
    on: OnceLock<Vec<u8>>,
    off: OnceLock<Vec<u8>>,
}

impl Pair {
    const fn new(
        voice: fn(Pulse, f64, f64) -> f64,
        lengths_ms: [usize; 4],
        gains: [f64; 2],
    ) -> Self {
        Self {
            voice,
            lengths_ms,
            gains,
            on: OnceLock::new(),
            off: OnceLock::new(),
        }
    }

    fn render(&self, enabled: bool) -> Vec<u8> {
        let [rise, fall, gap, tail] = self.lengths_ms;
        let [on_gain, off_gain] = self.gains;
        let ms = if enabled { rise } else { fall + gap + tail };
        let mut wav = Vec::with_capacity(44 + 2 * ms * SAMPLES_PER_MS);
        wav.resize(44, 0);
        let append = |wav: &mut Vec<u8>, pulse, ms, gain: f64| {
            let length = ms * SAMPLES_PER_MS;
            for i in 0..length {
                let t = i as f64 / f64::from(RATE);
                let x = i as f64 / (length - 1) as f64;
                let sample = ((self.voice)(pulse, t, x) * gain).round() as i16;
                wav.extend_from_slice(&sample.to_le_bytes());
            }
        };
        if enabled {
            append(&mut wav, Pulse::Rise, rise, on_gain);
        } else {
            append(&mut wav, Pulse::Fall, fall, off_gain);
            wav.resize(wav.len() + 2 * gap * SAMPLES_PER_MS, 0);
            append(&mut wav, Pulse::Tail, tail, off_gain);
        }
        // RIFF WAVE, uncompressed 16-bit mono PCM. All sizes are in bytes.
        let bytes = wav.len() as u32 - 44;
        wav[..4].copy_from_slice(b"RIFF");
        wav[4..8].copy_from_slice(&(bytes + 36).to_le_bytes());
        wav[8..24].copy_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav[24..28].copy_from_slice(&RATE.to_le_bytes());
        wav[28..32].copy_from_slice(&(RATE * 2).to_le_bytes());
        wav[32..40].copy_from_slice(b"\x02\0\x10\0data");
        wav[40..44].copy_from_slice(&bytes.to_le_bytes());
        wav
    }
}

// Durations in ms [rise, fall, gap, tail] and fixed on/off PCM gains matched
// by perceptual loudness. Original uses its own historical scaling.
// The buffers stay valid for the entire process, even across rapid toggles.
fn wav(style: SoundStyle, enabled: bool) -> &'static [u8] {
    static GLASS: Pair = Pair::new(
        voices::glass,
        [296, 120, 28, 178],
        [4586.917599, 4278.680117],
    );
    static SPARK: Pair = Pair::new(
        voices::spark,
        [176, 84, 38, 117],
        [5319.141448, 5080.669973],
    );
    static SWITCH: Pair = Pair::new(
        voices::switch,
        [146, 70, 43, 100],
        [11786.778700, 9333.748796],
    );
    static DROP: Pair = Pair::new(
        voices::droplet,
        [157, 80, 35, 115],
        [7238.734969, 6137.284794],
    );
    static ORIGINAL: Pair = Pair::new(voices::original, [165, 82, 34, 113], [1., 1.]);
    let pair = match style {
        SoundStyle::Glass => &GLASS,
        SoundStyle::Spark => &SPARK,
        SoundStyle::Switch => &SWITCH,
        SoundStyle::Drop => &DROP,
        SoundStyle::Original => &ORIGINAL,
    };
    let slot = if enabled { &pair.on } else { &pair.off };
    slot.get_or_init(|| pair.render(enabled))
}

pub(super) fn play(style: SoundStyle, enabled: bool) -> Result<(), &'static str> {
    // Async PlaySound can accept a request even without a playback device.
    // SAFETY: This query takes no arguments and returns only a device count.
    if unsafe { waveOutGetNumDevs() } == 0 {
        return Err(UNAVAILABLE);
    }
    let wav = wav(style, enabled);
    // SAFETY: With SND_MEMORY this points to a complete in-memory WAVE file.
    // Windows replaces our previous sound rather than queuing stale cues.
    let started = unsafe {
        PlaySoundA(
            PCSTR(wav.as_ptr()),
            None,
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        )
    };
    if started.as_bool() {
        Ok(())
    } else {
        Err(UNAVAILABLE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(wav: &[u8]) -> Vec<i16> {
        wav[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(i16::from_le_bytes)
            .collect()
    }

    use SoundStyle::*;
    const STYLES: [SoundStyle; 5] = [Glass, Spark, Switch, Drop, Original];

    #[test]
    fn all_cues_are_unique_bounded_pcm_with_soft_edges() {
        let mut seen = std::collections::HashSet::new();
        for style in STYLES {
            for enabled in [true, false] {
                let data = wav(style, enabled);
                assert!(std::ptr::eq(data, wav(style, enabled)));
                assert!(seen.insert(data), "{style:?} enabled={enabled}");
                check_pcm(data);
            }
        }
    }

    fn check_pcm(wav: &[u8]) {
        let word = |offset| u32::from_le_bytes(wav[offset..offset + 4].try_into().unwrap());
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(word(4) as usize, wav.len() - 8);
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(word(16), 16);
        assert_eq!(word(20), 0x0001_0001);
        assert_eq!(word(24), RATE);
        assert_eq!(word(28), RATE * 2);
        assert_eq!(word(32), 0x0010_0002);
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(word(40) as usize, wav.len() - 44);
        let pcm = samples(wav);
        let peak = pcm.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!((4_000..18_000).contains(&peak));
        assert!((140..=330).contains(&(pcm.len() / SAMPLES_PER_MS)));
        assert_eq!(pcm[0], 0);
        assert_eq!(pcm.last(), Some(&0));
        assert!(pcm.windows(2).all(|w| w[0].abs_diff(w[1]) < 6_500));
    }

    #[test]
    fn enabled_is_one_pulse_and_paused_is_two_lower_pulses() {
        // Count cycles between 30 and 55 ms into each pulse, past the
        // initial contact sound but before even the shortest pulse ends.
        fn pitches(wav: &[u8]) -> Vec<usize> {
            let pcm = samples(wav);
            let (frames, _) = pcm.as_chunks::<SAMPLES_PER_MS>();
            frames
                .split(|ms| ms.iter().all(|&s| s == 0))
                .filter(|pulse| !pulse.is_empty())
                .map(|pulse| {
                    pulse[30..55]
                        .as_flattened()
                        .windows(2)
                        .filter(|w| w[0] <= 0 && w[1] > 0)
                        .count()
                })
                .collect()
        }
        for style in STYLES {
            let on = pitches(wav(style, true));
            let off = pitches(wav(style, false));
            assert_eq!(on.len(), 1, "{style:?}");
            assert_eq!(off.len(), 2, "{style:?}");
            assert!(on[0] > off[0] && off[0] > off[1], "{style:?}");
        }
    }
}
