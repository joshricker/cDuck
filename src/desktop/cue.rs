// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Short, local feedback for the global ducking shortcut.
mod decode;
mod voices;

use crate::config::{CustomSounds, Settings, SoundStyle};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use voices::Pulse;
use windows::{
    Win32::Media::Audio::{
        PlaySoundA, SND_ASYNC, SND_MEMORY, SND_NODEFAULT, SND_SYNC, waveOutGetNumDevs,
    },
    core::PCSTR,
};

const RATE: u32 = 48_000;
const SAMPLES_PER_MS: usize = RATE as usize / 1000;
const UNAVAILABLE: &str = "Shortcut sound unavailable. Check your Windows output device.";
type Wave = Arc<[u8]>;
type Decoded = Result<Wave, &'static str>;

struct Pair {
    voice: fn(Pulse, f64, f64) -> f64,
    lengths_ms: [usize; 4],
    gains: [f64; 2],
    on: OnceLock<Wave>,
    off: OnceLock<Wave>,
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
        wave_header(&mut wav, RATE, 1);
        wav
    }
}

// RIFF WAVE, uncompressed 16-bit PCM. All sizes are in bytes.
fn wave_header(wav: &mut [u8], rate: u32, channels: u16) {
    let bytes = wav.len() as u32 - 44;
    wav[..4].copy_from_slice(b"RIFF");
    wav[4..8].copy_from_slice(&(bytes + 36).to_le_bytes());
    wav[8..22].copy_from_slice(b"WAVEfmt \x10\0\0\0\x01\0");
    wav[22..24].copy_from_slice(&channels.to_le_bytes());
    wav[24..28].copy_from_slice(&rate.to_le_bytes());
    wav[28..32].copy_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
    wav[32..34].copy_from_slice(&(2 * channels).to_le_bytes());
    wav[34..40].copy_from_slice(b"\x10\0data");
    wav[40..44].copy_from_slice(&bytes.to_le_bytes());
}

// Durations in ms [rise, fall, gap, tail] and fixed on/off PCM gains matched
// by perceptual loudness. Original uses its own historical scaling.
// The buffers stay valid for the entire process, even across rapid toggles.
fn wav(style: SoundStyle, enabled: bool) -> &'static Wave {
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
        SoundStyle::Glass | SoundStyle::Custom => &GLASS,
        SoundStyle::Spark => &SPARK,
        SoundStyle::Switch => &SWITCH,
        SoundStyle::Drop => &DROP,
        SoundStyle::Original => &ORIGINAL,
    };
    let slot = if enabled { &pair.on } else { &pair.off };
    slot.get_or_init(|| pair.render(enabled).into())
}

// Both generated and decoded sounds have our 44-byte PCM header. The byte
// rate already includes the number of channels and bytes per sample.
fn duration(wave: &[u8]) -> Duration {
    let bytes_per_second = u32::from_le_bytes(wave[28..32].try_into().unwrap());
    Duration::from_secs_f64((wave.len() - 44) as f64 / f64::from(bytes_per_second))
}

// Windows can still be reading a buffer after PlaySound returns. Retain the
// last successful buffer across edits, and never stop a newer hotkey sound
// in response to a late Stop or Cancel from Settings.
struct Playing {
    _buffer: Wave,
    preview: bool,
}

static PLAYING: Mutex<Option<Playing>> = Mutex::new(None);

fn stop_if_preview(playing: &mut Option<Playing>, stop: impl FnOnce() -> bool) {
    if playing.as_ref().is_some_and(|cue| cue.preview) && stop() {
        *playing = None;
    }
}

fn play(wave: Wave, preview: bool) -> Result<(), &'static str> {
    // Async PlaySound can accept a request even without a playback device.
    // SAFETY: This query takes no arguments and returns only a device count.
    if unsafe { waveOutGetNumDevs() } == 0 {
        return Err(UNAVAILABLE);
    }
    let mut playing = PLAYING.lock().unwrap();
    // SAFETY: With SND_MEMORY this points to a complete in-memory WAVE file.
    // Windows replaces our previous sound rather than queuing stale cues.
    let started = unsafe {
        PlaySoundA(
            PCSTR(wave.as_ptr()),
            None,
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        )
    };
    if started.as_bool() {
        *playing = Some(Playing {
            _buffer: wave,
            preview,
        });
        Ok(())
    } else {
        Err(UNAVAILABLE)
    }
}

// Attenuate only the local 16-bit samples, never the Windows session or the
// original file. Copy on write keeps the full-volume cache unchanged.
fn attenuate(mut wave: Wave, volume: u8) -> Wave {
    if volume < 100 {
        for bytes in Arc::make_mut(&mut wave)[44..].as_chunks_mut::<2>().0 {
            let sample = i32::from(i16::from_le_bytes(*bytes));
            *bytes = ((sample * i32::from(volume) / 100) as i16).to_le_bytes();
        }
    }
    wave
}

struct Scaled {
    original: Wave,
    volume: u8,
    output: Wave,
}

struct Clip {
    path: PathBuf,
    data: OnceLock<Decoded>,
}

impl Clip {
    fn load(&self) -> Decoded {
        self.data.get_or_init(|| decode::load(&self.path)).clone()
    }
}

#[derive(Default)]
struct Slot {
    saved: Option<Arc<Clip>>,
    picked: Option<Arc<Clip>>,
    scaled: Option<Scaled>,
}

impl Slot {
    fn find(&self, path: &Path) -> Option<&Arc<Clip>> {
        self.picked
            .iter()
            .chain(&self.saved)
            .find(|clip| clip.path.as_os_str() == path)
    }

    // Cache at most one scaled copy per direction. Repeated shortcuts
    // reuse it even for a multi-megabyte stereo file.
    fn at_volume(&mut self, original: Wave, volume: u8) -> Wave {
        if volume >= 100 {
            return original;
        }
        if let Some(scaled) = &self.scaled
            && scaled.volume == volume
            && Arc::ptr_eq(&original, &scaled.original)
        {
            return scaled.output.clone();
        }
        let output = attenuate(original.clone(), volume);
        self.scaled = Some(Scaled {
            original,
            volume,
            output: output.clone(),
        });
        output
    }
}

#[derive(Default)]
pub(super) struct Library {
    slots: [Slot; 2],
}

const CHOOSE: &str = "Use Choose to select a sound file.";
const MISSING: &str = "Custom sound unavailable. Using Glass. Choose the file again in Settings.";

impl Library {
    pub(super) fn file_warnings(&self, files: &CustomSounds) -> serde_json::Value {
        let check = |enabled: bool| {
            let path = files.path(enabled)?;
            let clip = self.slots[enabled as usize].find(path)?;
            match decode::open(&clip.path) {
                Err(decode::NOT_FOUND) => Some("File missing. Replace or clear it."),
                Err(_) => Some("File unreadable. Replace or clear it."),
                Ok(_) if matches!(clip.data.get(), Some(Err(_))) => {
                    Some("Sound unavailable. Choose the file again.")
                }
                Ok(_) => None,
            }
        };
        serde_json::json!({"on":check(true), "off":check(false)})
    }

    pub(super) fn pick(&mut self, enabled: bool, path: PathBuf) -> Result<(), &'static str> {
        path.to_str()
            .ok_or("Choose a file with a valid Windows name.")?;
        let wave = decode::load(&path)?;
        self.slots[enabled as usize].picked = Some(Arc::new(Clip {
            path,
            data: OnceLock::from(Ok(wave)),
        }));
        Ok(())
    }

    pub(super) fn discard(&mut self) {
        self.stop_preview();
        for slot in &mut self.slots {
            slot.picked = None;
            slot.scaled = None;
        }
    }

    pub(super) fn validate(&self, files: &CustomSounds) -> Result<(), &'static str> {
        for enabled in [true, false] {
            if let Some(path) = files.path(enabled) {
                self.slots[enabled as usize].find(path).ok_or(CHOOSE)?;
            }
        }
        Ok(())
    }

    // Run at startup and after a successful save. A hotkey never opens a file.
    pub(super) fn sync(&mut self, settings: &Settings) {
        for enabled in [true, false] {
            let slot = &mut self.slots[enabled as usize];
            let next = settings.custom_sounds.path(enabled).map(|path| {
                slot.find(path).cloned().unwrap_or_else(|| {
                    Arc::new(Clip {
                        path: path.to_owned(),
                        data: OnceLock::new(),
                    })
                })
            });
            slot.saved = next;
            slot.picked = None;
            slot.scaled = None;
            if settings.sound_style == SoundStyle::Custom
                && settings.hotkey
                && settings.toggle_sounds
                && let Some(clip) = &slot.saved
                && clip.data.get().is_none()
            {
                let clip = clip.clone();
                let _ = std::thread::Builder::new()
                    .name("shortcut-sound".into())
                    .spawn(move || {
                        let _ = clip.load();
                    });
            }
        }
    }

    fn preview_wave(
        &self,
        style: SoundStyle,
        enabled: bool,
        path: Option<&Path>,
    ) -> Result<Option<Wave>, &'static str> {
        if style == SoundStyle::Custom
            && let Some(path) = path
        {
            return self.slots[enabled as usize]
                .find(path)
                .ok_or(CHOOSE)?
                .load()
                .map(Some);
        }
        Ok(None)
    }

    pub(super) fn stop_preview(&mut self) {
        stop_if_preview(&mut PLAYING.lock().unwrap(), || {
            // SAFETY: A null sound with zero flags stops the asynchronous
            // sound. The lock keeps its backing memory alive through the call.
            unsafe { PlaySoundA(PCSTR::null(), None, SND_SYNC) }.as_bool()
        });
    }

    pub(super) fn preview(
        &mut self,
        style: SoundStyle,
        enabled: bool,
        path: Option<&Path>,
        volume: u8,
    ) -> Result<Duration, &'static str> {
        self.stop_preview();
        if volume == 0 {
            return Ok(Duration::ZERO);
        }
        let raw = self
            .preview_wave(style, enabled, path)?
            .unwrap_or_else(|| wav(style, enabled).clone());
        let length = duration(&raw);
        let wave = self.slots[enabled as usize].at_volume(raw, volume);
        play(wave, true)?;
        Ok(length)
    }

    fn saved_wave(&self, style: SoundStyle, enabled: bool) -> Result<Option<Wave>, &'static str> {
        if style == SoundStyle::Custom
            && let Some(clip) = &self.slots[enabled as usize].saved
        {
            // A shortcut pressed during startup gets Glass without a false
            // missing-file warning while the background load finishes.
            return match clip.data.get() {
                Some(Ok(wave)) => Ok(Some(wave.clone())),
                Some(Err(_)) => Err(MISSING),
                None => Ok(None),
            };
        }
        Ok(None)
    }

    pub(super) fn toggle(
        &mut self,
        style: SoundStyle,
        enabled: bool,
        volume: u8,
    ) -> Result<(), &'static str> {
        if volume == 0 {
            return Ok(());
        }
        let result = self.saved_wave(style, enabled);
        // The Custom style uses Glass for a blank or unavailable slot.
        let raw = match &result {
            Ok(Some(wave)) => wave,
            _ => wav(style, enabled),
        };
        let wave = self.slots[enabled as usize].at_volume(raw.clone(), volume);
        play(wave, false)?;
        result.map(|_| ())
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

    fn sound(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/sounds")
            .join(name)
    }

    #[test]
    fn cue_volume_preserves_source_and_header_and_never_amplifies() {
        let mut bytes = vec![0; 44];
        for sample in [i16::MIN, i16::MAX, -200, 200] {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        wave_header(&mut bytes, 44_100, 2);
        let raw = Wave::from(bytes);
        let mut slot = Slot::default();
        assert!(Arc::ptr_eq(&slot.at_volume(raw.clone(), 100), &raw));
        assert!(Arc::ptr_eq(&slot.at_volume(raw.clone(), u8::MAX), &raw));
        let half = slot.at_volume(raw.clone(), 50);
        assert_eq!(&raw[..44], &half[..44]);
        assert_eq!(samples(&half), [-16384, 16383, -100, 100]);
        assert!(Arc::ptr_eq(&half, &slot.at_volume(raw.clone(), 50)));
        assert_eq!(
            samples(&slot.at_volume(raw.clone(), 25)),
            [-8192, 8191, -50, 50]
        );
        assert_eq!(samples(&attenuate(raw.clone(), 0)), [0; 4]);
        assert_eq!(samples(&raw), [i16::MIN, i16::MAX, -200, 200]);
        let glass = wav(Glass, true);
        let scaled = slot.at_volume(glass.clone(), 25);
        assert!(
            samples(&scaled)
                .iter()
                .zip(samples(glass))
                .all(|(a, b)| *a == b / 4)
        );
    }

    #[test]
    fn preview_duration_accounts_for_rate_and_stereo_and_mute_is_silent() {
        assert_eq!(duration(wav(Glass, true)), Duration::from_millis(296));
        assert_eq!(duration(wav(Glass, false)), Duration::from_millis(326));
        for name in ["tone.mp3", "tone.ogg", "opus.ogg"] {
            let wave = decode::load(&sound(name)).unwrap();
            assert!(duration(&wave).abs_diff(Duration::from_secs(1)) < Duration::from_millis(50));
        }
        let mut library = Library::default();
        assert_eq!(library.preview(Glass, true, None, 0), Ok(Duration::ZERO));
        assert_eq!(library.toggle(Glass, false, 0), Ok(()));
    }

    #[test]
    fn stop_preview_preserves_newer_hotkey_and_keeps_audio_alive_until_success() {
        let mut current = Some(Playing {
            _buffer: wav(Spark, false).clone(),
            preview: true,
        });
        stop_if_preview(&mut current, || false);
        assert!(current.is_some());
        stop_if_preview(&mut current, || true);
        assert!(current.is_none());
        stop_if_preview(&mut current, || panic!("nothing to stop"));
        current = Some(Playing {
            _buffer: wav(Switch, true).clone(),
            preview: false,
        });
        stop_if_preview(&mut current, || panic!("newer cue must keep playing"));
        assert!(current.is_some());
    }

    #[test]
    fn file_warnings_use_only_known_paths_and_detect_removed_or_bad_files() {
        let files = CustomSounds {
            on: Some(sound("tone.mp3")),
            off: Some(sound("absent.wav")),
        };
        let mut library = Library::default();
        let empty = serde_json::json!({"on":null, "off":null});
        assert_eq!(library.file_warnings(&files), empty);
        library.sync(&Settings {
            custom_sounds: files.clone(),
            ..Settings::default()
        });
        let warnings = library.file_warnings(&files);
        assert_eq!(warnings["on"], serde_json::Value::Null);
        assert!(warnings["off"].as_str().unwrap().contains("missing"));
        let good = library.slots[1].saved.as_ref().unwrap();
        assert!(
            good.data.get().is_none(),
            "checking a file must not decode it"
        );
        good.data.set(Err("decode failed")).unwrap();
        assert!(library.file_warnings(&files)["on"].is_string());
        assert_eq!(library.file_warnings(&CustomSounds::default()), empty);
    }

    #[test]
    fn only_picked_files_can_be_previewed_or_committed_and_edits_are_isolated() {
        let mut library = Library::default();
        let mut files = CustomSounds {
            on: Some(sound("tone.mp3")),
            off: Some(sound("tone.ogg")),
        };
        assert_eq!(library.validate(&files), Err(CHOOSE));
        assert_eq!(
            library.preview_wave(Custom, true, files.path(true)),
            Err(CHOOSE)
        );
        for enabled in [true, false] {
            library
                .pick(enabled, files.path(enabled).unwrap().to_owned())
                .unwrap();
            assert!(library.saved_wave(Custom, enabled).unwrap().is_none());
            assert_eq!(wav(Custom, enabled), wav(Glass, enabled));
        }
        assert!(library.validate(&files).is_ok());
        let on = library
            .preview_wave(Custom, true, files.path(true))
            .unwrap()
            .unwrap();
        let off = library
            .preview_wave(Custom, false, files.path(false))
            .unwrap()
            .unwrap();
        assert_ne!(on.len(), off.len());
        assert!(
            library
                .preview_wave(Glass, true, files.path(true))
                .unwrap()
                .is_none()
        );
        assert_eq!(
            library.preview_wave(Custom, true, files.path(false)),
            Err(CHOOSE)
        );
        let mut config = Settings {
            sound_style: Custom,
            custom_sounds: files.clone(),
            ..Settings::default()
        };
        library.sync(&config);
        library.pick(true, sound("opus.ogg")).unwrap();
        assert!(library.pick(true, sound("missing.wav")).is_err());
        files.on = Some(sound("opus.ogg"));
        assert!(library.validate(&files).is_ok());
        assert!(Arc::ptr_eq(
            &library.saved_wave(Custom, true).unwrap().unwrap(),
            &on
        ));
        assert!(Arc::ptr_eq(
            &library.saved_wave(Custom, false).unwrap().unwrap(),
            &off
        ));
        assert!(library.saved_wave(Spark, true).unwrap().is_none());
        library.discard();
        assert_eq!(library.validate(&files), Err(CHOOSE));
        config.custom_sounds.off = None;
        library.sync(&config);
        assert!(library.saved_wave(Custom, false).unwrap().is_none());
        assert!(Arc::ptr_eq(
            &library.saved_wave(Custom, true).unwrap().unwrap(),
            &on
        ));
    }

    #[test]
    fn saved_sound_is_reloaded_and_a_missing_file_only_affects_its_own_direction() {
        let settings = Settings {
            custom_sounds: CustomSounds {
                on: Some(sound("opus.ogg")),
                off: Some(sound("missing.ogg")),
            },
            sound_style: Custom,
            ..Settings::default()
        };
        let mut library = Library::default();
        library.sync(&settings);
        // Waiting for the same OnceLock also covers preview during preload.
        for enabled in [true, false] {
            let result =
                library.preview_wave(Custom, enabled, settings.custom_sounds.path(enabled));
            assert_eq!(result.is_ok(), enabled);
        }
        assert!(library.saved_wave(Custom, true).unwrap().is_some());
        assert_eq!(library.saved_wave(Custom, false), Err(MISSING));
    }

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
