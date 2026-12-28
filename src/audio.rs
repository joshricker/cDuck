//! Windows Core Audio discovery is slower than polling existing meters.
//! Rebuild the list periodically and reuse the handles between scans.

use crate::{config::Profile, mic};
use std::path::Path;
use windows::Win32::{
    Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
    Foundation::{HANDLE, S_OK, STILL_ACTIVE},
    Media::Audio::{
        AudioSessionStateActive, AudioSessionStateExpired, DEVICE_STATE_ACTIVE, EDataFlow,
        Endpoints::IAudioEndpointVolume, Endpoints::IAudioMeterInformation, IAudioSessionControl,
        IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator,
        ISimpleAudioVolume, MMDeviceEnumerator, eCapture, eCommunications, eConsole, eRender,
    },
    System::{
        Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ},
        Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
    },
};
use windows::core::{Interface, Owned, PWSTR, Result};

#[derive(Default)]
pub struct Monitor {
    pub trigger_status: String,
    pub generation: u64,
    pub default_input: String,
    pub playback: Vec<Output>,
    pub inputs: Vec<Meter>,
    pub warnings: Vec<String>,
}

pub struct Output {
    pub name: String,
    pub sessions: Result<Vec<Meter>>,
}

pub struct Meter {
    pub id: String,
    pub name: String,
    pub peak: Option<f32>,
    pub latest: Option<f32>,
    interface: Option<IAudioMeterInformation>,
    pub session: Option<IAudioSessionControl2>,
    input_device: Option<IMMDevice>,
    direct: Option<Box<mic::Input>>,
    input_volume: Option<IAudioEndpointVolume>,
    app_volume: Option<ISimpleAudioVolume>,
    pid: Option<u32>,
    owner: Option<Owned<HANDLE>>,
}

impl Meter {
    fn new(name: String, interface: Result<IAudioMeterInformation>) -> Self {
        Self {
            id: String::new(),
            name,
            interface: interface.ok(),
            peak: None,
            latest: None,
            input_device: None,
            direct: None,
            input_volume: None,
            app_volume: None,
            session: None,
            pid: None,
            owner: None,
        }
    }

    pub fn label(&self) -> String {
        let Some(session) = &self.session else {
            if let Some(input) = &self.direct {
                let (status, error) = input.status();
                return format!("{} [direct · {}]", self.name, error.unwrap_or(status));
            }
            return self.name.clone();
        };
        // SAFETY: The session is held for this entire call. Read its state on
        // each redraw because an app can pause between device scans.
        let status = match unsafe { session.GetState() } {
            Ok(state) if state == AudioSessionStateActive => "active",
            Ok(state) if state == AudioSessionStateExpired => "expired",
            Ok(_) => "idle",
            Err(_) => "unavailable",
        };
        match self.pid {
            Some(pid) => format!("{} [{status}] (PID {pid})", self.name),
            None => format!("{} [{status}]", self.name),
        }
    }

    pub fn direct_status(&self) -> (Option<&'static str>, Option<&str>) {
        self.direct.as_ref().map_or((None, None), |input| {
            let (status, error) = input.status();
            (Some(status), error)
        })
    }

    fn sample(&mut self, direct: bool) {
        if direct != self.direct.is_some() {
            self.peak = None;
        }
        let level = if let Some(device) = self.input_device.as_ref().filter(|_| direct) {
            let input = self
                .direct
                .get_or_insert_with(|| Box::new(mic::Input::open(device)));
            input.sample(device)
        } else {
            self.direct = None;
            // SAFETY: The interface is owned here and used only on the scanning thread.
            self.interface
                .as_ref()
                .and_then(|meter| unsafe { meter.GetPeakValue() }.ok())
                .map(mic::Reading::single)
        };
        self.record(level);
    }

    fn record(&mut self, level: Option<mic::Reading>) {
        self.latest = window_peak(None, level.as_ref().map(|r| r.latest));
        self.peak = if self.direct.is_some() && self.latest.is_none() {
            None
        } else {
            window_peak(self.peak, level.map(|r| r.peak))
        };
    }

    pub fn volume(&self) -> Option<f32> {
        // SAFETY: Read only the playback session's own mixer slider.
        unsafe { self.app_volume.as_ref()?.GetMasterVolume().ok() }
    }

    pub fn active(&self) -> bool {
        self.session.as_ref().is_some_and(|session| {
            // SAFETY: The audio worker owns this live Windows session.
            unsafe { session.GetState() }.is_ok_and(|s| s == AudioSessionStateActive)
        })
    }

    // The process can close between discovery scans, even while the session's
    // volume interface still accepts writes. A paused player is still alive.
    pub fn playback_ended(&self) -> bool {
        self.owner
            .as_ref()
            .is_some_and(|owner| process_exited(**owner))
            || self.session.as_ref().is_some_and(|session| {
                // SAFETY: The audio worker holds the session throughout the query.
                unsafe { session.GetState() }.is_ok_and(|state| state == AudioSessionStateExpired)
            })
    }

    pub fn muted(&self) -> bool {
        // SAFETY: These are the volume controls for this exact source.
        unsafe {
            self.input_volume
                .as_ref()
                .and_then(|volume| volume.GetMute().ok())
                .or_else(|| {
                    self.app_volume
                        .as_ref()
                        .and_then(|volume| volume.GetMute().ok())
                })
                .is_some_and(|muted| muted.as_bool())
        }
    }
}

// Keep short sounds visible for one display frame. None means no valid
// sample in this window, which is different from a successful silent reading.
fn window_peak(previous: Option<f32>, reading: Option<f32>) -> Option<f32> {
    match reading {
        Some(value) if value.is_finite() => {
            Some(previous.unwrap_or(0.0).max(value.clamp(0.0, 1.0)))
        }
        _ => previous,
    }
}

impl Monitor {
    pub fn rescan(&mut self) -> Result<()> {
        // Release old sessions first so closed apps don't stay alive in our list.
        self.generation = self.generation.wrapping_add(1);
        self.playback.clear();
        self.default_input.clear();
        let mut previous = std::mem::take(&mut self.inputs);
        self.warnings.clear();

        // SAFETY: The caller initialized COM on this thread before scanning.
        let devices: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };

        // SAFETY: Both roles use the same live capture enumerator.
        self.default_input = unsafe {
            devices
                .GetDefaultAudioEndpoint(eCapture, eCommunications)
                .or_else(|_| devices.GetDefaultAudioEndpoint(eCapture, eConsole))
        }
        .map(|device| input_id(&device))
        .unwrap_or_default();
        let playback = self.scan_devices(&devices, eRender);
        let inputs = self.scan_devices(&devices, eCapture);
        // Preserve an open stream (or its retry timer) across scans, keyed by
        // physical endpoint even when a trigger follows the default device.
        for input in &mut self.inputs {
            if let Some(old) = previous.iter_mut().find(|old| old.id == input.id) {
                input.direct = old.direct.take();
                input.peak = old.peak;
            }
        }
        match (playback, inputs) {
            (Err(error), Err(_)) => return Err(error),
            (Err(error), _) => self.warnings.push(format!("Playback scan failed: {error}")),
            (_, Err(error)) => self.warnings.push(format!("Input scan failed: {error}")),
            _ => {}
        }
        Ok(())
    }

    fn scan_devices(&mut self, devices: &IMMDeviceEnumerator, flow: EDataFlow) -> Result<()> {
        // SAFETY: The collection stays alive while we access its entries by index.
        let collection = unsafe { devices.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)? };
        for index in 0..unsafe { collection.GetCount()? } {
            let device = match unsafe { collection.Item(index) } {
                Ok(device) => device,
                Err(error) => {
                    self.warnings.push(format!("Device unavailable: {error}"));
                    continue;
                }
            };
            let name = device_name(&device)
                .ok()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Unnamed device".into());
            if flow == eRender {
                let sessions = playback_sessions(&device);
                self.playback.push(Output { name, sessions });
            } else {
                // SAFETY: Activating the endpoint meter does not open a recording stream.
                let meter = unsafe { device.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None) };
                let mut input = Meter::new(name, meter);
                input.id = input_id(&device);
                input.input_volume = unsafe { device.Activate(CLSCTX_ALL, None) }.ok();
                input.input_device = Some(device);
                self.inputs.push(input);
            }
        }
        Ok(())
    }

    fn meters(&mut self) -> impl Iterator<Item = &mut Meter> {
        self.playback
            .iter_mut()
            .filter_map(|device| device.sessions.as_mut().ok())
            .flatten()
            .chain(&mut self.inputs)
    }

    pub fn sample(&mut self, profile: &Profile, enabled: bool) {
        for meter in self
            .playback
            .iter_mut()
            .filter_map(|d| d.sessions.as_mut().ok())
            .flatten()
        {
            meter.sample(false);
        }
        for input in &mut self.inputs {
            input.sample(mic::requested(
                profile,
                enabled,
                &self.default_input,
                &input.id,
            ));
        }
    }

    pub fn sources(&self) -> impl Iterator<Item = &Meter> {
        self.playback
            .iter()
            .filter_map(|device| device.sessions.as_ref().ok())
            .flatten()
            .chain(&self.inputs)
            .filter(|m| !m.id.is_empty())
    }

    pub fn reset_peaks(&mut self) {
        for meter in self.meters() {
            meter.peak = None;
        }
    }
}

fn input_id(device: &IMMDevice) -> String {
    // SAFETY: GetId returns a null-terminated string owned by the caller.
    unsafe {
        let Ok(raw) = device.GetId() else {
            return String::new();
        };
        let name = raw.to_string();
        CoTaskMemFree(Some(raw.0.cast()));
        name.map(|id| format!("input:{id}")).unwrap_or_default()
    }
}

fn device_name(device: &IMMDevice) -> Result<String> {
    // SAFETY: Read a documented property while the device and store are alive.
    let store = unsafe { device.OpenPropertyStore(STGM_READ)? };
    let value = unsafe { store.GetValue(&PKEY_Device_FriendlyName)? };
    Ok(value.to_string())
}

fn playback_sessions(device: &IMMDevice) -> Result<Vec<Meter>> {
    // SAFETY: Use the device's session manager and its list on this thread.
    let manager: IAudioSessionManager2 = unsafe { device.Activate(CLSCTX_ALL, None)? };
    let sessions = unsafe { manager.GetSessionEnumerator()? };
    let mut meters = Vec::new();
    for index in 0..unsafe { sessions.GetCount()? } {
        // Preserve every session, even when several share a Discord process ID.
        match unsafe { sessions.GetSession(index) }.and_then(session_meter) {
            Ok(Some(meter)) => meters.push(meter),
            Ok(None) => (), // Expired while we were scanning.
            Err(error) => meters.push(Meter::new(
                format!("Session unavailable: {error}"),
                Err(error),
            )),
        }
    }
    Ok(meters)
}

fn session_meter(control: IAudioSessionControl) -> Result<Option<Meter>> {
    let session = control.cast::<IAudioSessionControl2>()?;
    // SAFETY: These queries use a live COM reference and no raw buffers.
    let state = unsafe { session.GetState()? };
    if state == AudioSessionStateExpired {
        return Ok(None);
    }
    // S_FALSE is also a successful call, but only S_OK means system sounds.
    let (name, pid, id, owner) = if unsafe { session.IsSystemSoundsSession() } == S_OK {
        ("System sounds".to_owned(), None, "system".to_owned(), None)
    } else {
        let pid = unsafe { session.GetProcessId()? };
        let (name, owner) = process_info(pid).unzip();
        let id = name
            .as_ref()
            .map(|name| format!("app:{}", name.to_lowercase()))
            .unwrap_or_default();
        (
            name.unwrap_or_else(|| "Unknown app".into()),
            Some(pid),
            id,
            owner,
        )
    };
    Ok(Some(Meter {
        id,
        name,
        pid,
        owner,
        peak: None,
        latest: None,
        input_device: None,
        direct: None,
        input_volume: None,
        app_volume: session.cast().ok(),
        interface: session.cast().ok(),
        session: Some(session),
    }))
}

fn process_exited(process: HANDLE) -> bool {
    let mut code = 0;
    // SAFETY: The caller holds a query handle to the original process, so
    // a reused PID cannot redirect this check to another application.
    unsafe { GetExitCodeProcess(process, &mut code) }.is_ok() && code != STILL_ACTIVE.0 as u32
}

fn process_info(pid: u32) -> Option<(String, Owned<HANDLE>)> {
    // SAFETY: Owned keeps the query handle alive until the next scan. Windows gets
    // the exact writable buffer size in UTF-16 code units, including room for NUL.
    let process =
        unsafe { Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?) };
    let mut buffer = vec![0u16; 32768];
    let mut len = buffer.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            *process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut len,
        )
        .ok()?;
    }
    let path = String::from_utf16_lossy(&buffer[..len as usize]);
    Some((
        Path::new(&path).file_name()?.to_string_lossy().into_owned(),
        process,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_and_unreadable_are_distinct() {
        assert_eq!(window_peak(None, None), None);
        assert_eq!(window_peak(None, Some(0.0)), Some(0.0));
        assert_eq!(window_peak(None, Some(f32::NAN)), None);
    }

    #[test]
    fn brief_peak_survives_quieter_samples_until_next_frame() {
        let mut monitor = Monitor::default();
        let mut input = Meter::new("Mic".into(), Err(windows::Win32::Foundation::E_FAIL.into()));
        for level in [Some(0.8), None, Some(0.3)] {
            input.record(level.map(mic::Reading::single));
        }
        assert_eq!(input.peak, Some(0.8));
        monitor.inputs.push(input);
        monitor.reset_peaks();
        assert_eq!(monitor.inputs[0].peak, None);
    }

    #[test]
    fn stereo_input_drives_the_default_mic_trigger_without_a_windows_peak_meter() {
        use crate::{
            config::{DEFAULT_INPUT, Settings},
            pcm::Format,
            trigger::Detector,
        };
        use std::time::{Duration, Instant};

        // Two-channel 48 kHz 16-bit PCM. The headset uses channel two only.
        let format =
            Format::parse(&[1, 0, 2, 0, 128, 187, 0, 0, 0, 238, 2, 0, 4, 0, 16, 0, 0, 0]).unwrap();
        let mut mic = Meter::new(
            "Headset".into(),
            Err(windows::Win32::Foundation::E_FAIL.into()),
        );
        mic.id = "input:headset".into();
        let mut monitor = Monitor {
            default_input: mic.id.clone(),
            inputs: vec![mic],
            ..Monitor::default()
        };
        let mut settings = Settings::default();
        settings.profiles[0].triggers[1].direct_input = true;
        let mut detector = Detector::default();
        let now = Instant::now();
        for tick in 0..30 {
            let packet = if tick < 8 { [0, 0, 0, 64] } else { [0; 4] };
            monitor.inputs[0].record(format.peak(&packet).map(mic::Reading::single));
            detector.tick(
                settings.profile(),
                &monitor,
                now + Duration::from_millis(tick * 10),
            );
            if tick == 0 {
                assert!(detector.firing.is_empty());
            }
            if tick == 7 {
                assert_eq!(detector.firing, [DEFAULT_INPUT]);
                assert_eq!(monitor.inputs[0].peak, Some(0.5));
                monitor.reset_peaks();
            }
        }
        assert_eq!(monitor.inputs[0].peak, Some(0.0));
        assert!(detector.firing.is_empty());
    }

    #[test]
    fn shows_only_the_executable_name() {
        let expected = std::env::current_exe().unwrap();
        let (name, owner) = process_info(std::process::id()).unwrap();
        assert!(!process_exited(*owner));
        assert_eq!(Some(name.as_str()), expected.file_name().unwrap().to_str());
    }

    #[test]
    fn notices_a_process_exit_before_the_next_scan() {
        use std::{
            os::windows::{io::AsRawHandle, process::CommandExt},
            process::{Command, Stdio},
        };
        let mut child = Command::new(std::env::current_exe().unwrap())
            .arg("--list")
            .stdout(Stdio::null())
            .creation_flags(0x08000000) // CREATE_NO_WINDOW
            .spawn()
            .unwrap();
        let handle = HANDLE(child.as_raw_handle());
        assert!(child.wait().unwrap().success());
        assert!(process_exited(handle));
    }

    #[test]
    fn inaccessible_process_has_no_name() {
        assert!(process_info(0).is_none());
    }
}
