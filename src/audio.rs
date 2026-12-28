// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Windows Core Audio discovery is slower than polling existing meters.
//! Rebuild the list periodically and reuse the handles between scans.

use crate::{
    app_audio,
    capture::Reading,
    config::{DEFAULT_INPUT, Profile},
    mic,
};
use std::{collections::HashMap, ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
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
    pub default_output: String,
    pub(crate) output_scan_failed: bool,
    pub playback: Vec<Output>,
    pub inputs: Vec<Meter>,
    pub warnings: Vec<String>,
    isolated: HashMap<u32, app_audio::Meter>,
}

pub struct Output {
    pub id: String,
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
    // Only set from the live process handle. Never serialized into a frame.
    pub(crate) executable: Option<PathBuf>,
    pub app_status: Option<app_audio::Status>,
}

impl Meter {
    #[cfg(test)]
    pub fn simulated(id: &str, name: &str, level: f32) -> Self {
        let mut meter = Self::new(name.into(), Err(windows::Win32::Foundation::E_FAIL.into()));
        meter.id = id.into();
        meter.record(Some(Reading::single(level)));
        meter
    }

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
            executable: None,
            app_status: None,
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
        let status = match self.app_status {
            Some(meter) => format!(
                "{status} · isolated {}",
                meter.error().unwrap_or_else(|| meter.name().into())
            ),
            None => status.into(),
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
                .map(Reading::single)
        };
        self.record(level);
    }

    fn record(&mut self, level: Option<Reading>) {
        self.latest = window_peak(None, level.as_ref().map(|r| r.latest));
        self.peak = if self.direct.is_some() && self.latest.is_none() {
            None
        } else {
            window_peak(self.peak, level.map(|r| r.peak))
        };
    }

    fn isolated_reading(&mut self, status: app_audio::Status, reading: Option<Reading>) {
        // Never carry a peak from the Windows session meter into the new
        // display window or fall back to it while isolation starts or fails.
        if self.app_status != Some(status) || reading.is_none() {
            self.peak = None;
        }
        self.app_status = Some(status);
        self.record(reading);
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
    // Never let an old endpoint, process activation or mic retry timer
    // survive a power transition. Keep generation monotonic so the mixer
    // also retires its bindings, even if endpoint IDs do not change.
    pub(crate) fn invalidate(&mut self) {
        *self = Self {
            generation: self.generation.wrapping_add(1),
            ..Self::default()
        };
    }

    pub fn rescan(&mut self) -> Result<()> {
        // Release old sessions first so closed apps don't stay alive in our list.
        self.generation = self.generation.wrapping_add(1);
        // Check the original process handle before releasing it. A restarted
        // executable could receive the same PID and needs a fresh stream.
        for meter in self
            .playback
            .iter()
            .filter_map(|d| d.sessions.as_ref().ok())
            .flatten()
        {
            if let Some(pid) = meter.pid
                && self.isolated.contains_key(&pid)
                && meter
                    .owner
                    .as_ref()
                    .is_none_or(|owner| process_exited(**owner))
            {
                self.isolated.remove(&pid);
            }
        }
        self.playback.clear();
        self.default_input.clear();
        self.default_output.clear();
        self.output_scan_failed = true;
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
        .map(|device| endpoint_id(&device, "input"))
        .unwrap_or_default();
        // SAFETY: Resolve the current default output without starting a stream.
        self.default_output = unsafe { devices.GetDefaultAudioEndpoint(eRender, eConsole) }
            .map(|device| endpoint_id(&device, "output"))
            .unwrap_or_default();
        let playback = self.scan_devices(&devices, eRender);
        self.output_scan_failed = playback.is_err();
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
            (Err(error), _) => self.warnings.push(format!(
                "Cannot list outputs. Check Windows Sound settings. Retrying. {error}"
            )),
            (_, Err(error)) => self.warnings.push(format!(
                "Cannot list microphones. Check Windows Sound settings. Retrying. {error}"
            )),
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
                self.playback.push(Output {
                    id: endpoint_id(&device, "output"),
                    name,
                    sessions,
                });
            } else {
                // SAFETY: Activating the endpoint meter does not open a recording stream.
                let meter = unsafe { device.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None) };
                let mut input = Meter::new(name, meter);
                input.id = endpoint_id(&device, "input");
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
        self.sample_for_view(profile, enabled, true);
    }

    // A hidden window needs no display peaks. Keep collecting triggers and
    // threshold-gated targets so the very first duck still uses live audio.
    // Return whether a selected trigger is present for low-latency polling.
    pub(crate) fn sample_for_view(
        &mut self,
        profile: &Profile,
        enabled: bool,
        visible: bool,
    ) -> bool {
        let mut listening = false;
        let mut needed = |id: &str| {
            if visible {
                return true;
            }
            if enabled
                && !id.is_empty()
                && profile.triggers.iter().any(|t| {
                    t.enabled && (t.id == id || (t.id == DEFAULT_INPUT && id == self.default_input))
                })
            {
                listening = true;
                return true;
            }
            profile
                .targets
                .iter()
                .any(|t| t.id == id && t.enabled && t.threshold_db > -80)
        };
        for app in self.isolated.values_mut() {
            app.cached = None;
        }
        for meter in self
            .playback
            .iter_mut()
            .filter_map(|d| d.sessions.as_mut().ok())
            .flatten()
        {
            if !needed(&meter.id) {
                meter.app_status = None;
                meter.peak = None;
                meter.latest = None;
            } else if app_audio::requested(profile, enabled, &meter.id) {
                if let Some(pid) = meter.pid.filter(|&pid| pid != 0)
                    && let Some(owner) = &meter.owner
                    && !process_exited(**owner)
                {
                    let app = self
                        .isolated
                        .entry(pid)
                        .or_insert_with(|| app_audio::Meter::new(pid));
                    let (status, reading) = app.sample(pid);
                    meter.isolated_reading(status, reading);
                } else {
                    meter.isolated_reading(app_audio::Status::Starting, None);
                }
            } else {
                if meter.app_status.take().is_some() {
                    meter.peak = None;
                }
                meter.sample(false);
            }
        }
        // Pause, trigger removal, process exit, and profile changes release
        // the corresponding streams on this same worker thread.
        self.isolated.retain(|_, app| app.cached.is_some());
        for input in &mut self.inputs {
            if !needed(&input.id) {
                input.direct = None;
                input.peak = None;
                input.latest = None;
                continue;
            }
            input.sample(mic::requested(
                profile,
                enabled,
                &self.default_input,
                &input.id,
            ));
        }
        listening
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

fn endpoint_id(device: &IMMDevice, kind: &str) -> String {
    // SAFETY: GetId returns a null-terminated string owned by the caller.
    unsafe {
        let Ok(raw) = device.GetId() else {
            return String::new();
        };
        let name = raw.to_string();
        CoTaskMemFree(Some(raw.0.cast()));
        name.map(|id| format!("{kind}:{id}")).unwrap_or_default()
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
            Ok(None) => (), // Expired session or cDuck's own feedback.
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
    let (name, pid, id, owner, executable) = if unsafe { session.IsSystemSoundsSession() } == S_OK {
        (
            "System sounds".to_owned(),
            None,
            "system".to_owned(),
            None,
            None,
        )
    } else {
        let pid = unsafe { session.GetProcessId()? };
        // Leave our own feedback out of both app triggers and mixer targets.
        if pid == std::process::id() {
            return Ok(None);
        }
        let (executable, owner) = process_info(pid).unzip();
        let name = executable
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned());
        let id = name
            .as_ref()
            .map(|name| format!("app:{}", name.to_lowercase()))
            .unwrap_or_default();
        (
            name.unwrap_or_else(|| "Unknown app".into()),
            Some(pid),
            id,
            owner,
            executable,
        )
    };
    Ok(Some(Meter {
        id,
        name,
        pid,
        owner,
        executable,
        app_status: None,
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

fn process_info(pid: u32) -> Option<(PathBuf, Owned<HANDLE>)> {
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
    let path = OsString::from_wide(&buffer[..len as usize]);
    Some((path.into(), process))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_keeps_selected_triggers_live_and_releases_stale_samples_on_disconnect() {
        let settings = crate::config::Settings::default();
        let p = settings.profile();
        let mut monitor = Monitor {
            generation: 12,
            default_input: "input:usb".into(),
            default_output: "output:headphones".into(),
            inputs: vec![Meter::simulated("input:usb", "Mic", 0.4)],
            ..Default::default()
        };
        assert!(monitor.sample_for_view(p, true, false));
        monitor.default_input = "input:other".into();
        assert!(!monitor.sample_for_view(p, true, false));
        assert!(monitor.inputs[0].latest.is_none());
        assert!(monitor.inputs[0].peak.is_none());

        monitor.playback.push(Output {
            id: monitor.default_output.clone(),
            name: "Headphones".into(),
            sessions: Ok(vec![Meter::simulated(
                "app:discord.exe",
                "Discord.exe",
                1.0,
            )]),
        });
        assert!(monitor.sample_for_view(p, true, false));
        assert!(!monitor.sample_for_view(p, false, false));
        monitor.invalidate();
        assert_eq!(monitor.generation, 13);
        assert_eq!(monitor.sources().count(), 0);
        assert!(monitor.default_input.is_empty());
        assert!(monitor.default_output.is_empty());
    }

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
            input.record(level.map(Reading::single));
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
            monitor.inputs[0].record(format.peak(&packet).map(Reading::single));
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
    fn a_mirrored_game_peak_cannot_hold_an_isolated_discord_trigger_open() {
        use crate::{app_audio::Status, config::Settings, trigger::Detector};
        use std::time::{Duration, Instant};
        use windows::Win32::Foundation::E_FAIL;

        let settings = Settings::default();
        let profile = settings.profile();
        assert!(app_audio::requested(profile, true, "app:discord.exe"));
        let mut detector = Detector::default();
        let mut monitor = Monitor::default();
        let mut sessions = Vec::new();
        for name in ["discord.exe", "discord.exe", "noita.exe", "noita.exe"] {
            let mut meter = Meter::new(name.into(), Err(E_FAIL.into()));
            meter.id = format!("app:{name}");
            // Both Discord's ordinary meter and the game report audio.
            meter.record(Some(Reading::single(0.126)));
            sessions.push(meter);
        }
        monitor.playback.push(Output {
            id: "output:test".into(),
            name: "Headphones".into(),
            sessions: Ok(sessions),
        });
        let start = Instant::now();
        for n in 0..60 {
            let sessions = monitor.playback[0].sessions.as_mut().unwrap();
            let speaking = (20..30).contains(&n);
            // The chat is quieter than the game and uses one stereo channel.
            let frame = [0.0f32, if speaking { 0.04 } else { 0.0 }].map(f32::to_le_bytes);
            let signal = crate::pcm::Format::STEREO_F32
                .peak(frame.as_flattened())
                .unwrap();
            sessions[0].isolated_reading(Status::Live, Some(Reading::single(signal)));
            sessions[1].isolated_reading(Status::Error(E_FAIL), None);
            if n == 0 {
                assert_eq!(sessions[0].peak, Some(0.0));
                assert_eq!(sessions[1].peak, None);
            }
            assert_eq!(sessions[2].latest, Some(0.126));
            detector.tick(profile, &monitor, start + Duration::from_millis(n * 10));
            if !(20..50).contains(&n) {
                assert!(detector.firing.is_empty());
            }
            if n == 29 {
                assert_eq!(detector.firing, ["app:discord.exe"]);
            }
        }
    }

    #[test]
    #[ignore = "monitors only the silent test executable using Windows process loopback"]
    fn isolated_process_is_shared_across_sessions_and_released_on_pause() {
        use crate::config::Settings;
        use windows::Win32::Foundation::E_FAIL;
        windows::core::init_mta().unwrap();
        let mut settings = Settings::default();
        let profile = &mut settings.profiles[0];
        let pid = std::process::id();
        let fake = || {
            let (path, owner) = process_info(pid).unwrap();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let mut meter = Meter::new(name.clone(), Err(E_FAIL.into()));
            meter.id = format!("app:{}", name.to_lowercase());
            meter.owner = Some(owner);
            meter.pid = Some(pid);
            meter
        };
        profile.triggers[0].id = fake().id;
        profile.triggers[0].isolate_app = true;
        let mut monitor = Monitor::default();
        monitor.playback.push(Output {
            id: "output:test".into(),
            name: "Test".into(),
            sessions: Ok(vec![fake(), fake()]),
        });
        for enabled in [false, true, false, true] {
            monitor.sample(profile, enabled);
            assert_eq!(monitor.isolated.len(), usize::from(enabled));
        }
        monitor.playback[0].sessions = Ok(vec![fake()]);
        monitor.sample(profile, true);
        assert_eq!(monitor.isolated.len(), 1);
        profile.triggers.clear();
        monitor.sample(profile, true);
        assert!(monitor.isolated.is_empty());
        assert!(monitor.sources().all(|m| m.app_status.is_none()));
        monitor.playback[0].sessions = Ok(vec![fake()]);
        profile.triggers = Settings::default().profiles.remove(0).triggers;
        profile.triggers[0].id = fake().id;
        assert!(monitor.sample_for_view(profile, true, false));
        assert_eq!(monitor.isolated.len(), 1);
        monitor.invalidate();
        assert!(monitor.isolated.is_empty());
    }

    #[test]
    fn process_path_matches_its_executable() {
        let expected = std::env::current_exe().unwrap();
        let (path, owner) = process_info(std::process::id()).unwrap();
        assert!(!process_exited(*owner));
        assert_eq!(path, expected);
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
