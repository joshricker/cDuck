//! Opt-in shared-mode microphone metering. The audio worker owns every
//! interface. Only a peak is retained after returning each packet to Windows.

use crate::{
    config::{DEFAULT_INPUT, Profile},
    pcm::Format,
};
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::E_ACCESSDENIED,
    Media::Audio::{
        AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_DEVICE_IN_USE, AUDCLNT_E_DEVICE_INVALIDATED,
        AUDCLNT_E_SERVICE_NOT_RUNNING, AUDCLNT_E_UNSUPPORTED_FORMAT, AUDCLNT_SHAREMODE_SHARED,
        IAudioCaptureClient, IAudioClient, IMMDevice, WAVEFORMATEX,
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

// A delayed poll can drain several packets. Preserve the loudest for the
// display, but never confirm a trigger on an old click followed by silence.
pub struct Reading {
    pub latest: f32,
    pub peak: f32,
}

impl Reading {
    pub fn single(value: f32) -> Self {
        Self {
            latest: value,
            peak: value,
        }
    }

    fn push(&mut self, value: f32) {
        self.latest = value;
        self.peak = self.peak.max(value);
    }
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
            stream: Stream::open(device),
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
        match stream.read().and_then(|batch| {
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

struct Stream {
    capture: IAudioCaptureClient,
    client: IAudioClient,
    format: Format,
}

impl Stream {
    fn open(device: &IMMDevice) -> Result<Self, String> {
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
            let format = initialized?;
            let capture = client.GetService().map_err(explain)?;
            client.Start().map_err(explain)?;
            Ok(Self {
                capture,
                client,
                format,
            })
        }
    }

    fn read(&self) -> Result<Option<Reading>, String> {
        let mut batch = None;
        // Bound the work even if a driver keeps delivering more packets.
        for _ in 0..32 {
            let mut data = std::ptr::null_mut();
            let (mut frames, mut flags) = (0, 0);
            // SAFETY: One reader on this thread. Borrow only the frames Windows
            // supplies, never dereference a silent packet, release every nonempty
            // buffer on this thread before propagating a decoding error.
            unsafe {
                if self.capture.GetNextPacketSize().map_err(explain)? == 0 {
                    break;
                }
                self.capture
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                    .map_err(explain)?;
                if frames == 0 {
                    break;
                }
                let len = (frames as usize).checked_mul(self.format.block_align());
                let value = if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    Some(0.0)
                } else if let Some(len) =
                    len.filter(|&len| len <= isize::MAX as usize && !data.is_null())
                {
                    self.format.peak(std::slice::from_raw_parts(data, len))
                } else {
                    None
                };
                self.capture.ReleaseBuffer(frames).map_err(explain)?;
                let value = value.ok_or("Windows returned invalid microphone samples.")?;
                batch
                    .get_or_insert_with(|| Reading::single(value))
                    .push(value);
            }
        }
        Ok(batch)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: A Stream is constructed only after Start succeeds.
        let _ = unsafe { self.client.Stop() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;

    #[test]
    fn a_click_in_a_backlog_is_visible_but_the_latest_packet_is_quiet() {
        let mut batch = Reading::single(0.1);
        batch.push(0.9);
        batch.push(0.0);
        assert_eq!(batch.peak, 0.9);
        assert_eq!(batch.latest, 0.0);
    }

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
