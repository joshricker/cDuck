// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Isolated meter for playback rendered by a trigger process and its children.
//! The Windows completion callback only signals readiness. The audio worker
//! owns the activation operation, opens the stream and consumes the packets.

use crate::{
    capture::{Reading, Stream},
    config::Profile,
    pcm::Format,
};
use std::{
    mem::ManuallyDrop,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{E_POINTER, E_UNEXPECTED, ERROR_TIMEOUT},
        Media::Audio::{
            AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
            AUDCLNT_STREAMFLAGS_LOOPBACK, AUDIOCLIENT_ACTIVATION_PARAMS,
            AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, ActivateAudioInterfaceAsync,
            IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
            IActivateAudioInterfaceCompletionHandler_Impl, IAudioClient,
            PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX,
        },
        System::{
            Com::{
                BLOB,
                StructuredStorage::{
                    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
                },
            },
            Variant::VT_BLOB,
        },
    },
    core::{HRESULT, Interface, Ref, Result, implement},
};

pub fn requested(profile: &Profile, enabled: bool, id: &str) -> bool {
    enabled
        && id.starts_with("app:")
        && profile
            .triggers
            .iter()
            .any(|t| t.enabled && t.isolate_app && t.id == id)
}

struct Request {
    ready: AtomicBool,
    params: AUDIOCLIENT_ACTIVATION_PARAMS,
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Completion(Arc<Request>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Completion_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        self.0.ready.store(true, Ordering::Release);
        Ok(())
    }
}

struct Activation {
    operation: IActivateAudioInterfaceAsyncOperation,
    request: Arc<Request>,
    started: Instant,
}

impl Activation {
    fn begin(pid: u32) -> Result<Self> {
        let request = Arc::new(Request {
            ready: AtomicBool::new(false),
            params: AUDIOCLIENT_ACTIVATION_PARAMS {
                ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
                Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                    ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                        TargetProcessId: pid,
                        ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                    },
                },
            },
        });
        let handler: IActivateAudioInterfaceCompletionHandler = Completion(request.clone()).into();
        // The input-only blob borrows the request's memory. Do not let
        // PropVariantClear free it. Windows retains the completion handler,
        // keeping the request alive even if the trigger is removed meanwhile.
        let blob = ManuallyDrop::new(PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_BLOB,
                    Anonymous: PROPVARIANT_0_0_0 {
                        blob: BLOB {
                            cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                            pBlobData: std::ptr::from_ref(&request.params).cast_mut().cast(),
                        },
                    },
                    ..Default::default()
                }),
            },
        });
        // SAFETY: This is the documented process-loopback virtual interface
        // with an input VT_BLOB and an agile, thread-safe completion object.
        let operation = unsafe {
            ActivateAudioInterfaceAsync(
                VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
                &IAudioClient::IID,
                Some(&*blob),
                &handler,
            )?
        };
        Ok(Self {
            operation,
            request,
            started: Instant::now(),
        })
    }

    fn poll(&self) -> Result<Option<Stream>> {
        if !self.request.ready.load(Ordering::Acquire) {
            if self.started.elapsed() >= Duration::from_secs(5) {
                return Err(HRESULT::from_components(1, 7, ERROR_TIMEOUT.0).into());
            }
            return Ok(None);
        }
        // This virtual client need not expose a device mix format. Request
        // stereo float so integer conversion dither cannot trigger a
        // high-gain meter when Discord is silent.
        let format = WAVEFORMATEX {
            wFormatTag: 3, // WAVE_FORMAT_IEEE_FLOAT
            nChannels: 2,
            nSamplesPerSec: 48_000,
            nAvgBytesPerSec: 384_000,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        let mut status = E_UNEXPECTED;
        let mut object = None;
        // SAFETY: The callback has fired. Check the operation and activation
        // results separately before using the returned COM object.
        let client = unsafe {
            self.operation.GetActivateResult(&mut status, &mut object)?;
            status.ok()?;
            let client: IAudioClient = object.ok_or(E_POINTER)?.cast()?;
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                1_000_000,
                0,
                &format,
                None,
            )?;
            client
        };
        Stream::start(client, Format::STEREO_F32).map(Some)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    Starting,
    Live,
    Error(HRESULT),
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Live => "live",
            Self::Error(_) => "error",
        }
    }

    pub fn error(self) -> Option<String> {
        if let Self::Error(code) = self {
            Some(format!(
                "Windows couldn't isolate app audio (0x{:08X}). cDuck will retry. Turn off isolation to use the normal meter.",
                code.0 as u32
            ))
        } else {
            None
        }
    }
}

enum State {
    Starting(Activation),
    Live(Stream),
    Failed(HRESULT, Instant),
}

// One stream per process even when it owns multiple sessions or outputs.
// The caller clears the cache once per poll and prunes unused streams.
pub struct Meter {
    state: State,
    last: Option<(f32, Instant)>,
    pub cached: Option<(Status, Option<Reading>)>,
}

impl Meter {
    pub fn new(pid: u32) -> Self {
        let state = match Activation::begin(pid) {
            Ok(op) => State::Starting(op),
            Err(e) => State::Failed(e.code(), Instant::now()),
        };
        Self {
            state,
            last: None,
            cached: None,
        }
    }

    pub fn sample(&mut self, pid: u32) -> (Status, Option<Reading>) {
        if let Some(sample) = self.cached {
            return sample;
        }
        if matches!(self.state, State::Failed(_, at) if at.elapsed() >= Duration::from_secs(5)) {
            *self = Self::new(pid);
        }
        let sample = match self.poll() {
            Ok(sample) => sample,
            Err(error) => {
                self.state = State::Failed(error.code(), Instant::now());
                self.last = None;
                (Status::Error(error.code()), None)
            }
        };
        self.cached = Some(sample);
        sample
    }

    fn poll(&mut self) -> Result<(Status, Option<Reading>)> {
        if let State::Starting(op) = &self.state
            && let Some(stream) = op.poll()?
        {
            self.state = State::Live(stream);
        }
        match &self.state {
            State::Starting(_) => Ok((Status::Starting, None)),
            State::Failed(code, _) => Ok((Status::Error(*code), None)),
            State::Live(stream) => {
                let level = observe(&mut self.last, stream.read()?, Instant::now());
                Ok((Status::Live, Some(level)))
            }
        }
    }
}

// Applications can stop rendering altogether while silent. A brief gap
// between packets must not break speech confirmation or hold ducking open.
fn observe(last: &mut Option<(f32, Instant)>, reading: Option<Reading>, now: Instant) -> Reading {
    if let Some(reading) = reading {
        *last = Some((reading.latest, now));
        return reading;
    }
    let held = last.filter(|(_, at)| now.duration_since(*at) <= Duration::from_millis(30));
    Reading::single(held.map_or(0.0, |(peak, _)| peak))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Settings;

    #[test]
    fn only_selected_enabled_app_triggers_request_isolation() {
        let mut settings = Settings::default();
        let p = &mut settings.profiles[0];
        let discord = "app:discord.exe";
        assert!(requested(p, true, discord));
        p.triggers[0].isolate_app = false;
        assert!(!requested(p, true, discord));
        p.triggers[0].isolate_app = true;
        p.triggers[1].isolate_app = true;
        assert!(!requested(p, true, "app:noita.exe"));
        assert!(!requested(p, true, "input:default"));
        assert!(!requested(p, false, discord));
        p.triggers[0].enabled = false;
        assert!(!requested(p, true, discord));
    }

    #[test]
    fn silence_and_stopped_rendering_clear_the_meter() {
        let mut last = None;
        let start = Instant::now();
        let mut read = |ms, peak: Option<f32>| {
            observe(
                &mut last,
                peak.map(Reading::single),
                start + Duration::from_millis(ms),
            )
            .latest
        };
        assert_eq!(read(0, None), 0.0);
        assert_eq!(read(10, Some(0.5)), 0.5);
        assert_eq!(read(20, None), 0.5);
        assert_eq!(read(30, Some(0.0)), 0.0);
        assert_eq!(read(40, Some(0.6)), 0.6);
        assert_eq!(read(80, None), 0.0);
    }

    #[test]
    #[ignore = "requires a Windows build with process loopback. Only monitors this silent test process"]
    fn isolate_this_silent_process() {
        windows::core::init_mta().unwrap();
        let pid = std::process::id();
        let mut meter = Meter::new(pid);
        let deadline = Instant::now() + Duration::from_secs(7);
        let mut live = 0;
        while Instant::now() < deadline {
            meter.cached = None;
            let (status, reading) = meter.sample(pid);
            assert!(status.error().is_none(), "{:?}", status.error());
            if status == Status::Live {
                assert_eq!(reading.unwrap().peak, 0.0);
                live += 1;
                if live >= 20 && meter.last.is_some() {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("process loopback did not deliver a packet");
    }
}
