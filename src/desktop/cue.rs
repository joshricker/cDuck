// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Short, local feedback for the global ducking shortcut.
use std::{f32::consts::TAU, sync::LazyLock};
use windows::{
    Win32::Media::Audio::{PlaySoundA, SND_ASYNC, SND_MEMORY, SND_NODEFAULT, waveOutGetNumDevs},
    core::PCSTR,
};

const RATE: u32 = 48_000;
const SAMPLES_PER_MS: usize = RATE as usize / 1000;
const UNAVAILABLE: &str = "Shortcut sound unavailable. Check your Windows output device.";

// The buffers stay valid for the entire process, even across rapid toggles.
static ON: LazyLock<Vec<u8>> = LazyLock::new(|| render(true));
static OFF: LazyLock<Vec<u8>> = LazyLock::new(|| render(false));

pub(super) fn play(enabled: bool) -> Result<(), &'static str> {
    // Async PlaySound can accept a request even without a playback device.
    // SAFETY: This query takes no arguments and returns only a device count.
    if unsafe { waveOutGetNumDevs() } == 0 {
        return Err(UNAVAILABLE);
    }
    let wav = if enabled { &ON } else { &OFF };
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

fn chirp(wav: &mut Vec<u8>, ms: usize, from: f32, to: f32) {
    let length = ms * SAMPLES_PER_MS;
    for i in 0..length {
        let t = i as f32 / RATE as f32;
        let x = i as f32 / (length - 1) as f32;
        // Integrate a pitch sweep that settles gently at its final frequency.
        let phase = TAU * t * (from + (to - from) * x * (1.0 - x / 3.0));
        let tone = phase.sin() + 0.12 * (phase * 2.0).sin();
        // Short attack and long, rounded release keep the edges click-free.
        let edge = (t / 0.006).min((1.0 - x) / 0.45).min(1.0);
        let envelope = edge * edge * (3.0 - 2.0 * edge) * (1.0 - 0.60 * x);
        let sample = (tone * envelope * 5600.0) as i16;
        wav.extend_from_slice(&sample.to_le_bytes());
    }
}

fn render(enabled: bool) -> Vec<u8> {
    // One bright upward sweep means enabled. Two lower downward pulses
    // mean paused, so timing alone is enough to tell them apart.
    let mut wav = vec![0; 44];
    if enabled {
        chirp(&mut wav, 165, 530.0, 1080.0);
    } else {
        chirp(&mut wav, 82, 660.0, 440.0);
        wav.resize(wav.len() + 2 * 34 * SAMPLES_PER_MS, 0);
        chirp(&mut wav, 113, 450.0, 285.0);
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

    #[test]
    fn both_cues_are_bounded_pcm_with_soft_edges() {
        for wav in [&*ON, &*OFF] {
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
            assert!((4_000..6_000).contains(&peak));
            assert!(pcm.len() < RATE as usize / 4);
            assert_eq!(pcm[0], 0);
            assert_eq!(pcm.last(), Some(&0));
            assert!(pcm.windows(2).all(|w| w[0].abs_diff(w[1]) < 950));
        }
    }

    #[test]
    fn enabled_rises_once_and_paused_falls_twice() {
        // Count cycles in equal-length windows to test the actual sound.
        fn cycles(pcm: &[i16], ms: usize) -> usize {
            pcm[ms * SAMPLES_PER_MS..(ms + 25) * SAMPLES_PER_MS]
                .windows(2)
                .filter(|pair| pair[0] <= 0 && pair[1] > 0)
                .count()
        }
        let on = samples(&ON);
        let off = samples(&OFF);
        assert!(cycles(&on, 95) > cycles(&on, 8) + 6);
        assert!(cycles(&off, 8) > cycles(&off, 46));
        assert!(cycles(&off, 124) > cycles(&off, 180));
        assert!(
            off[82 * SAMPLES_PER_MS..116 * SAMPLES_PER_MS]
                .iter()
                .all(|&v| v == 0)
        );
        assert!(
            on.as_chunks::<{ 5 * SAMPLES_PER_MS }>()
                .0
                .iter()
                .all(|chunk| chunk.iter().any(|&v| v != 0))
        );
    }
}
