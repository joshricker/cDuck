// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Convert short local cues into self-contained PCM. Nothing from the file's
//! headers, metadata or compressed packets goes directly to the Windows mixer.
use std::{
    fs::File,
    io::{Cursor, Read},
    path::{Component, Path, Prefix},
    sync::Arc,
};
use symphonia::core::{
    codecs::registry::CodecRegistry,
    common::Limit,
    formats::{TrackType, probe::Hint},
    io::MediaSourceStream,
    meta::MetadataOptions,
};

const MAX_BYTES: usize = 10 * 1024 * 1024;
const MAX_SECONDS: usize = 10;
const INVALID: &str = "Could not decode that sound. Choose a valid WAV, MP3 or OGG file.";
const UNREADABLE: &str = "Could not read the sound. Choose a local file you can open.";
pub(super) const NOT_FOUND: &str = "Could not find the sound. Choose the file again.";
const TOO_BIG: &str = "Choose a sound file no larger than 10 MB.";
const TOO_LONG: &str = "Choose a sound up to 10 seconds long.";
const UNSUPPORTED: &str = "Choose a mono or stereo sound between 8 and 192 kHz.";

// The settings check uses the same path restrictions as the decoder. Only
// inspect the open handle, without reading the contents or decoding a cue.
pub(super) fn open(path: &Path) -> Result<(File, String), &'static str> {
    // Saved preferences are local file references, never URLs or UNC shares.
    if !path.is_absolute()
        || !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
    {
        return Err(UNREADABLE);
    }
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(extension.as_str(), "wav" | "mp3" | "ogg") {
        return Err("Choose a .wav, .mp3 or .ogg sound file.");
    }
    let file = File::open(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => NOT_FOUND,
        _ => UNREADABLE,
    })?;
    let info = file.metadata().map_err(|_| UNREADABLE)?;
    if !info.is_file() {
        return Err(UNREADABLE);
    }
    if info.len() > MAX_BYTES as u64 {
        return Err(TOO_BIG);
    }
    Ok((file, extension))
}

pub(super) fn load(path: &Path) -> Result<Arc<[u8]>, &'static str> {
    let (file, extension) = open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| UNREADABLE)?;
    if bytes.len() > MAX_BYTES {
        return Err(TOO_BIG);
    }
    // A malformed input must not take down the controller.
    std::panic::catch_unwind(|| decode(bytes, &extension)).unwrap_or(Err(INVALID))
}

fn decode(bytes: Vec<u8>, extension: &str) -> Result<Arc<[u8]>, &'static str> {
    let stream = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let meta = MetadataOptions::default()
        .limit_tag_bytes(Limit::Maximum(4096))
        .limit_visual_bytes(Limit::Maximum(0));
    let mut format = symphonia::default::get_probe()
        .probe(
            Hint::new().with_extension(extension),
            stream,
            Default::default(),
            meta,
        )
        .map_err(|_| INVALID)?;
    let track = format.default_track(TrackType::Audio).ok_or(INVALID)?;
    let id = track.id;
    let parameters = track
        .codec_params
        .as_ref()
        .and_then(|codec| codec.audio())
        .ok_or(INVALID)?;
    if parameters
        .channels
        .as_ref()
        .is_some_and(|channels| channels.count() > 2)
    {
        return Err(UNSUPPORTED);
    }
    let mut codecs = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut codecs);
    codecs.register_audio_decoder::<symphonia_opus::OpusDecoder>();
    let mut decoder = codecs
        .make_audio_decoder(parameters, &Default::default())
        .map_err(|_| INVALID)?;
    let mut samples = Vec::<i16>::new();
    let mut wave = vec![0; 44];
    let mut spec = None;
    while let Some(packet) = format.next_packet().map_err(|_| INVALID)? {
        if packet.track_id != id {
            continue;
        }
        let audio = decoder.decode(&packet).map_err(|_| INVALID)?;
        let rate = audio.spec().rate();
        let channels = audio.spec().channels().count();
        if !(8_000..=192_000).contains(&rate) || !(1..=2).contains(&channels) {
            return Err(UNSUPPORTED);
        }
        if *spec.get_or_insert((rate, channels)) != (rate, channels) {
            return Err(INVALID);
        }
        // Check the actual decoded length, even for variable bitrate or
        // untrusted headers. Never reserve based on the reported duration.
        let count = audio.samples_interleaved();
        if (wave.len() - 44) / 2 + count > rate as usize * channels * MAX_SECONDS {
            return Err(TOO_LONG);
        }
        samples.resize(count, 0);
        audio.copy_to_slice_interleaved(&mut samples);
        wave.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    }
    let (rate, channels) = spec.ok_or(INVALID)?;
    if wave.len() == 44 {
        return Err(INVALID);
    }
    super::wave_header(&mut wave, rate, channels as u16);
    Ok(wave.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compressed_cues_keep_both_channels_and_the_correct_speed() {
        // Original one-second sine tones with distinct frequencies per channel.
        // Check the actual decoded signal without requiring playback hardware.
        for (name, rate, hz) in [
            ("tone.mp3", 44100, [440, 660]),
            ("tone.ogg", 48000, [550, 770]),
            ("opus.ogg", 48000, [620, 930]),
        ] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/sounds")
                .join(name);
            let wave = load(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(wave[22..24], [2, 0]);
            assert_eq!(
                u32::from_le_bytes(wave[24..28].try_into().unwrap()) as usize,
                rate
            );
            let frames = (wave.len() - 44) / 4;
            assert!(frames.abs_diff(rate) < rate / 20, "{name}: {frames} frames");
            for (channel, frequency) in hz.into_iter().enumerate() {
                let offset = 44 + 2 * channel;
                let samples: Vec<_> = (rate / 4..3 * rate / 4)
                    .map(|i| {
                        let i = offset + 4 * i;
                        i16::from_le_bytes([wave[i], wave[i + 1]])
                    })
                    .collect();
                let measured = samples.windows(2).filter(|w| w[0] <= 0 && w[1] > 0).count() * 2;
                assert!(
                    measured.abs_diff(frequency) <= 4,
                    "{name} channel {channel}: {measured} Hz"
                );
            }
        }
    }

    #[test]
    fn stereo_pcm_survives_conversion_at_its_original_rate() {
        let mut input = vec![0; 44];
        for _ in 0..4410 {
            input.extend_from_slice(&[12, 30, 45, 210]);
        }
        super::super::wave_header(&mut input, 44100, 2);
        assert_eq!(&*decode(input.clone(), "wav").unwrap(), input);
    }

    #[test]
    fn invalid_empty_oversize_and_long_files_are_rejected() {
        for ext in ["mp3", "ogg", "wav"] {
            assert_eq!(decode(b"no audio here".to_vec(), ext).unwrap_err(), INVALID);
        }
        let mut input = vec![0; 44];
        super::super::wave_header(&mut input, 8000, 1);
        assert!(decode(input.clone(), "wav").is_err());
        input.resize(44 + 8000 * 2 * MAX_SECONDS, 0);
        super::super::wave_header(&mut input, 8000, 1);
        assert!(decode(input.clone(), "wav").is_ok());
        input.extend([0, 0]);
        super::super::wave_header(&mut input, 8000, 1);
        assert_eq!(decode(input, "wav").unwrap_err(), TOO_LONG);
        let path = std::env::temp_dir().join(format!("cduck-limit-{}.MP3", std::process::id()));
        let file = File::create_new(&path).unwrap();
        file.set_len(MAX_BYTES as u64 + 1).unwrap();
        drop(file);
        let error = load(&path).unwrap_err();
        std::fs::remove_file(path).unwrap();
        assert_eq!(error, TOO_BIG);
    }

    #[test]
    fn only_local_audio_files_can_be_opened() {
        for name in [
            r"\\server\share\x.wav",
            "a.mp3",
            "https://example.org/x.ogg",
            r"\\.\pipe\a.wav",
        ] {
            assert_eq!(load(Path::new(name)).unwrap_err(), UNREADABLE);
        }
        assert!(
            load(Path::new(r"C:\other.json"))
                .unwrap_err()
                .contains(".wav")
        );
    }
}
