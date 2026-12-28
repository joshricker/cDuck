// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Opt-in shared-mode microphone metering. The audio worker owns every
//! interface. Only a peak is retained after returning each packet to Windows.

use crate::{
    capture::{Reading, Stream},
    config::{DEFAULT_INPUT, Profile},
    pcm::Format,
};
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::E_ACCESSDENIED,
    Media::Audio::{
        AUDCLNT_E_DEVICE_IN_USE, AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_E_SERVICE_NOT_RUNNING,
        AUDCLNT_E_UNSUPPORTED_FORMAT, AUDCLNT_SHAREMODE_SHARED, IAudioClient, IMMDevice,
        WAVEFORMATEX,
    },
    System::Com::{CLSCTX_ALL, CoTaskMemFree},
};

pub fn requested(profile: &Profile, enabled: bool, default: &str, id: &str) -> bool {
    enabled
        && !id.is_empty()
        && profile.triggers.iter().any(|t| {
            t.enabled && t.direct_input && (t.id == id || (t.id == DEFAULT_INPUT && default == id))
        })
}

fn explain(error: windows::core::Error) -> String {
    let message = match error.code() {
        E_ACCESSDENIED => "Access denied. Check Windows microphone access for desktop apps.",
        AUDCLNT_E_DEVICE_IN_USE => "Mic busy. Check whether another app has exclusive access.",
        AUDCLNT_E_DEVICE_INVALIDATED => {
            "Mic disconnected. Check the device or choose another input."
        }
        AUDCLNT_E_SERVICE_NOT_RUNNING => "The Windows Audio service is unavailable.",
        AUDCLNT_E_UNSUPPORTED_FORMAT => "Windows rejected the microphone format.",
        _ => "Check the selected microphone and Windows microphone permissions.",
    };
    format!("{message} (0x{:08X})", error.code().0 as u32)
}

// A poll can fall between two audio packets. Bridge that short gap without
// treating missing data as sustained speech. An actual silent packet wins.
struct Level {
    last_packet: Instant,
    value: Option<f32>,
}

impl Level {
    fn observe(&mut self, peak: Option<f32>, now: Instant) -> Result<Option<f32>, String> {
        if let Some(peak) = peak {
            self.last_packet = now;
            self.value = Some(peak);
        }
        let gap = now.duration_since(self.last_packet);
        if gap >= Duration::from_secs(2) {
            return Err(
                "No mic data received. Check the device and Windows microphone access.".into(),
            );
        }
        if gap > Duration::from_millis(30) {
            self.value = None;
        }
        Ok(self.value)
    }
}

pub struct Input {
    stream: Result<Stream, String>,
    level: Level,
}

impl Input {
    pub fn open(device: &IMMDevice) -> Self {
        Self {
            stream: Stream::open_mic(device),
            level: Level {
                last_packet: Instant::now(),
                value: None,
            },
        }
    }

    pub fn status(&self) -> (&'static str, Option<&str>) {
        match &self.stream {
            Err(message) => ("error", Some(message)),
            Ok(_) if self.level.value.is_none() => ("starting", None),
            Ok(_) => ("live", None),
        }
    }

    pub fn sample(&mut self, device: &IMMDevice) -> Option<Reading> {
        if self.stream.is_err() && self.level.last_packet.elapsed() >= Duration::from_secs(5) {
            *self = Self::open(device);
        }
        let stream = self.stream.as_ref().ok()?;
        match stream.read().map_err(explain).and_then(|batch| {
            let latest = batch.as_ref().map(|r| r.latest);
            let level = self.level.observe(latest, Instant::now())?;
            Ok(batch.or_else(|| level.map(Reading::single)))
        }) {
            Ok(value) => value,
            Err(message) => {
                self.stream = Err(message); // Drop the failed stream before retrying.
                self.level.last_packet = Instant::now();
                None
            }
        }
    }
}

impl Stream {
    fn open_mic(device: &IMMDevice) -> Result<Self, String> {
        // SAFETY: This is an enumerated capture endpoint on the COM worker.
        // GetMixFormat returns a task-allocated WAVEFORMATEX and cbSize extra
        // bytes. Initialize uses that exact format before freeing it.
        unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(explain)?;
            let raw = client.GetMixFormat().map_err(explain)?;
            if raw.is_null() {
                return Err("Windows returned no microphone format.".into());
            }
            let len = size_of::<WAVEFORMATEX>() + usize::from((*raw).cbSize);
            let bytes = std::slice::from_raw_parts(raw.cast::<u8>(), len);
            let initialized = Format::parse(bytes)
                .map_err(String::from)
                .and_then(|format| {
                    // Request a 100 ms buffer. The worker drains it every ~10 ms.
                    client
                        .Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, raw, None)
                        .map_err(explain)?;
                    Ok(format)
                });
            CoTaskMemFree(Some(raw.cast()));
            Stream::start(client, initialized?).map_err(explain)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;

    #[test]
    fn capture_requires_an_enabled_explicit_selection_and_tracks_default_changes() {
        let mut settings = Settings::default();
        let p = &mut settings.profiles[0];
        let a = "input:headset";
        let b = "input:desk";
        assert!(!requested(p, true, a, a));
        p.triggers[1].direct_input = true;
        assert!(requested(p, true, a, a));
        assert!(!requested(p, true, b, a));
        assert!(requested(p, true, b, b));
        assert!(!requested(p, true, "", ""));
        assert!(!requested(p, false, a, a));
        p.triggers[1].id = a.into();
        assert!(requested(p, true, b, a));
        assert!(!requested(p, true, b, b));
        p.triggers[1].enabled = false;
        assert!(!requested(p, true, a, a));
    }

    #[test]
    fn silence_overrides_speech_and_missing_packets_expire() {
        let start = Instant::now();
        let mut level = Level {
            last_packet: start,
            value: None,
        };
        let mut read = |peak, ms| level.observe(peak, start + Duration::from_millis(ms));
        assert_eq!(read(None, 0).unwrap(), None);
        assert_eq!(read(Some(0.2), 10).unwrap(), Some(0.2));
        assert_eq!(read(None, 20).unwrap(), Some(0.2));
        assert_eq!(read(Some(0.0), 25).unwrap(), Some(0.0));
        assert_eq!(read(Some(0.8), 30).unwrap(), Some(0.8));
        assert_eq!(read(None, 65).unwrap(), None);
        assert!(read(None, 2030).is_err());
    }

    #[test]
    fn device_errors_explain_possible_next_steps() {
        assert!(explain(E_ACCESSDENIED.into()).contains("desktop apps"));
        assert!(explain(AUDCLNT_E_DEVICE_IN_USE.into()).contains("exclusive"));
        assert!(explain(AUDCLNT_E_DEVICE_INVALIDATED.into()).contains("0x88890004"));
    }
}
