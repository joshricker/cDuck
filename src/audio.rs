//! Windows Core Audio discovery is slower than polling existing meters.
//! Rebuild the list periodically and reuse the handles between scans.

use std::path::Path;
use windows::Win32::{
    Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
    Foundation::S_OK,
    Media::Audio::{
        AudioSessionStateActive, AudioSessionStateExpired, DEVICE_STATE_ACTIVE, EDataFlow,
        Endpoints::IAudioMeterInformation, IAudioSessionControl, IAudioSessionControl2,
        IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture,
        eRender,
    },
    System::{
        Com::{CLSCTX_ALL, CoCreateInstance, STGM_READ},
        Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
    },
};
use windows::core::{Interface, Owned, PWSTR, Result};

#[derive(Default)]
pub struct Monitor {
    pub playback: Vec<Output>,
    pub inputs: Vec<Meter>,
    pub warnings: Vec<String>,
}

pub struct Output {
    pub name: String,
    pub sessions: Result<Vec<Meter>>,
}

pub struct Meter {
    name: String,
    pub peak: Option<f32>,
    interface: Option<IAudioMeterInformation>,
    session: Option<IAudioSessionControl2>,
    pid: Option<u32>,
}

impl Meter {
    fn new(name: String, interface: Result<IAudioMeterInformation>) -> Self {
        Self {
            name,
            interface: interface.ok(),
            peak: None,
            session: None,
            pid: None,
        }
    }

    pub fn label(&self) -> String {
        let Some(session) = &self.session else {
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

    fn sample(&mut self) {
        if let Some(meter) = &self.interface {
            // SAFETY: The interface is owned here and used only on the scanning thread.
            let reading = unsafe { meter.GetPeakValue() }.ok();
            self.peak = window_peak(self.peak, reading);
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
        self.playback.clear();
        self.inputs.clear();
        self.warnings.clear();

        // SAFETY: The caller initialized COM on this thread before scanning.
        let devices: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };

        let playback = self.scan_devices(&devices, eRender);
        let inputs = self.scan_devices(&devices, eCapture);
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
                self.inputs.push(Meter::new(name, meter));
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

    pub fn sample(&mut self) {
        for meter in self.meters() {
            meter.sample();
        }
    }

    pub fn reset_peaks(&mut self) {
        for meter in self.meters() {
            meter.peak = None;
        }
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
    let (name, pid) = if unsafe { session.IsSystemSoundsSession() } == S_OK {
        ("System sounds".to_owned(), None)
    } else {
        let pid = unsafe { session.GetProcessId()? };
        let name = process_name(pid).unwrap_or_else(|| "Unknown app".into());
        (name, Some(pid))
    };
    Ok(Some(Meter {
        name,
        pid,
        peak: None,
        interface: session.cast().ok(),
        session: Some(session),
    }))
}

fn process_name(pid: u32) -> Option<String> {
    // SAFETY: Owned closes the new handle on every return path. Windows gets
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
    Some(Path::new(&path).file_name()?.to_string_lossy().into_owned())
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
        let mut input = Meter {
            name: "Mic".into(),
            peak: None,
            interface: None,
            session: None,
            pid: None,
        };
        for level in [Some(0.8), None, Some(0.3)] {
            input.peak = window_peak(input.peak, level);
        }
        assert_eq!(input.peak, Some(0.8));
        monitor.inputs.push(input);
        monitor.reset_peaks();
        assert_eq!(monitor.inputs[0].peak, None);
    }

    #[test]
    fn shows_only_the_executable_name() {
        let expected = std::env::current_exe().unwrap();
        assert_eq!(
            process_name(std::process::id()).as_deref(),
            expected.file_name().unwrap().to_str()
        );
    }

    #[test]
    fn inaccessible_process_has_no_name() {
        assert_eq!(process_name(0), None);
    }
}
