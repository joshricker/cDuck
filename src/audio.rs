//! A snapshot of the devices and playback sessions in this Windows session.

use std::path::Path;
use windows::Win32::{
    Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
    Foundation::S_OK,
    Media::Audio::{
        AudioSessionStateActive, AudioSessionStateExpired, DEVICE_STATE_ACTIVE, EDataFlow,
        IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator,
        MMDeviceEnumerator, eCapture, eRender,
    },
    System::{
        Com::{CLSCTX_ALL, CoCreateInstance, STGM_READ},
        Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
    },
};
use windows::core::{Interface, Owned, PWSTR, Result, init_mta};

pub fn print_inventory() -> Result<()> {
    init_mta()?;
    // SAFETY: COM is initialized and Windows owns the device enumerator class.
    let devices: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };

    println!("\nPlayback devices and app sessions");
    print_devices(&devices, eRender)?;
    println!("\nMicrophones and other inputs");
    print_devices(&devices, eCapture)
}

fn print_devices(devices: &IMMDeviceEnumerator, flow: EDataFlow) -> Result<()> {
    // SAFETY: The collection stays alive throughout the loop. A device can
    // disappear during the scan, so handle each lookup independently.
    let collection = unsafe { devices.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)? };
    let count = unsafe { collection.GetCount()? };
    if count == 0 {
        println!("  None available in this Windows session.");
    }

    for index in 0..count {
        let device = match unsafe { collection.Item(index) } {
            Ok(device) => device,
            Err(error) => {
                println!("  Device unavailable: {error}");
                continue;
            }
        };
        let name = device_name(&device).unwrap_or_default();
        println!(
            "  {}",
            if name.is_empty() {
                "Unnamed device"
            } else {
                &name
            }
        );
        if flow == eRender
            && let Err(error) = print_sessions(&device)
        {
            println!("    Sessions unavailable: {error}");
        }
    }
    Ok(())
}

fn device_name(device: &IMMDevice) -> Result<String> {
    // SAFETY: Read a documented property while the device and store are alive.
    let store = unsafe { device.OpenPropertyStore(STGM_READ)? };
    let value = unsafe { store.GetValue(&PKEY_Device_FriendlyName)? };
    Ok(value.to_string())
}

fn print_sessions(device: &IMMDevice) -> Result<()> {
    // SAFETY: Activate the session manager on a live playback endpoint.
    // We only query metadata. No audio stream is opened.
    let manager: IAudioSessionManager2 = unsafe { device.Activate(CLSCTX_ALL, None)? };
    let sessions = unsafe { manager.GetSessionEnumerator()? };
    let count = unsafe { sessions.GetCount()? };
    if count == 0 {
        println!("    No playback sessions.");
    }
    for index in 0..count {
        // Discord and other apps can have multiple sessions on one device.
        let entry = unsafe { sessions.GetSession(index) }
            .and_then(|session| session.cast::<IAudioSessionControl2>())
            .and_then(|session| session_label(&session));
        match entry {
            Ok(label) => println!("    {label}"),
            Err(error) => println!("    Session unavailable: {error}"),
        }
    }
    Ok(())
}

fn session_label(session: &IAudioSessionControl2) -> Result<String> {
    // SAFETY: These queries use a live COM reference and no raw buffers.
    let state = unsafe { session.GetState()? };
    // Active means an open, running stream. It can still be silent.
    let status = if state == AudioSessionStateActive {
        "active"
    } else if state == AudioSessionStateExpired {
        "expired"
    } else {
        "idle"
    };
    // S_FALSE also counts as a successful call, but only S_OK means system sounds.
    if unsafe { session.IsSystemSoundsSession() } == S_OK {
        return Ok(format!("System sounds [{status}]"));
    }
    let pid = unsafe { session.GetProcessId()? };
    let name = process_name(pid).unwrap_or_else(|| "Unknown app".into());
    Ok(format!("{name} [{status}] (PID {pid})"))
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
