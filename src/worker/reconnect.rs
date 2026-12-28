// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Windows integration test. A subprocess owns a silent, nonpersistent WASAPI
//! session. Only that test executable is eligible for volume changes.
use super::*;
use crate::config::{Mode, Target};
use std::{
    fs,
    os::windows::process::CommandExt,
    process::{Command as Process, Stdio},
    sync::atomic::{AtomicBool, Ordering},
};
use windows::{
    Win32::{
        Media::Audio::{
            AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_NOPERSIST, IAudioClient,
            IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eConsole, eRender,
        },
        System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree},
    },
    core::GUID,
};

fn silent_client() {
    windows::core::init_mta().unwrap();
    for level in [0.8, 0.7] {
        let guid = GUID::new().unwrap();
        // SAFETY: Use a unique session on the default output. No samples are
        // submitted. Free the device's format after Initialize has copied it.
        let client: IAudioClient = unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let device = devices.GetDefaultAudioEndpoint(eRender, eConsole).unwrap();
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).unwrap();
            let format = client.GetMixFormat().unwrap();
            let result = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_NOPERSIST,
                1_000_000,
                0,
                format,
                Some(&guid),
            );
            CoTaskMemFree(Some(format.cast()));
            result.unwrap();
            let volume: ISimpleAudioVolume = client.GetService().unwrap();
            volume.SetMasterVolume(level, std::ptr::null()).unwrap();
            client.Start().unwrap();
            client
        };
        // The parent closes stdin to exit, or writes one line to replace the session.
        let read = io::stdin().read_line(&mut String::new()).unwrap();
        // SAFETY: The client is running on its creating thread.
        unsafe { client.Stop().unwrap() };
        if read == 0 {
            break;
        }
    }
}

fn wait_for(worker: &Worker, id: &str, expected: Option<f64>) {
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        let state = worker.frame();
        let own = state["sources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == id && s["active"] == true);
        let level = own.and_then(|s| s["volume"].as_f64());
        if match expected {
            Some(expected) => level.is_some_and(|v| (v - expected).abs() < 0.1),
            None => own.is_none(),
        } {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "Expected {expected:?}, saw {level:?}. {}",
            state["error"]
        );
        thread::sleep(Duration::from_millis(30));
    }
}

#[test]
#[ignore = "requires Windows audio and no other running cDuck audio controller"]
fn rediscover_after_rejoin_and_restart() {
    use std::io::Write;
    const CHILD: &str = "CDUCK_TEST_SILENT_CLIENT";
    if std::env::var_os(CHILD).is_some() {
        return silent_client();
    }
    let exe = std::env::current_exe().unwrap();
    let name = exe.file_name().unwrap().to_str().unwrap().to_owned();
    let id = format!("app:{}", name.to_lowercase());
    let dir = std::env::temp_dir().join(format!("cduck-test-{:?}", GUID::new().unwrap()));
    let mut settings = Settings::default();
    let p = &mut settings.profiles[0];
    p.mode = Mode::Selected;
    p.triggers.clear();
    p.targets.push(Target {
        id: id.clone(),
        name,
        enabled: true,
        min: 0,
        max: 100,
        threshold_db: -80,
    });
    settings.save(&dir).unwrap();
    // Simulate the chosen button without injecting input into the user's
    // desktop. The polling thread, session, mixer and volume checks are real.
    let pressed = Arc::new(AtomicBool::new(false));
    let key = pressed.clone();
    let mut worker = start_in(dir.clone(), move |k| {
        k == b'V' && key.load(Ordering::Relaxed)
    })
    .unwrap();
    let launch = || {
        Process::new(&exe)
            .args([
                "--ignored",
                "--exact",
                "worker::reconnect::rediscover_after_rejoin_and_restart",
            ])
            .env(CHILD, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .creation_flags(0x08000000) // CREATE_NO_WINDOW
            .spawn()
            .unwrap()
    };

    let mut first = launch();
    wait_for(&worker, &id, Some(80.0));
    assert!(worker.enabled);
    assert_eq!(worker.frame()["enabled"], true);
    settings.profiles[0].push_to_talk = Some(push_to_talk::Binding {
        key: b'V',
        ctrl: false,
        shift: false,
        alt: false,
    });
    worker
        .send(&json!({"type":"save", "settings":settings}).to_string())
        .unwrap();
    pressed.store(true, Ordering::Relaxed);
    wait_for(&worker, &id, Some(16.0));
    assert_eq!(worker.frame()["pushToTalkHeld"], true);
    assert_eq!(worker.frame()["testing"], false);
    pressed.store(false, Ordering::Relaxed);
    wait_for(&worker, &id, Some(80.0));
    assert_eq!(worker.frame()["pushToTalkHeld"], false);
    worker.send(r#"{"type":"enable","enabled":false}"#).unwrap();

    worker.send(r#"{"type":"test"}"#).unwrap();
    wait_for(&worker, &id, Some(16.0));
    worker.send(r#"{"type":"enable","enabled":false}"#).unwrap();
    wait_for(&worker, &id, Some(80.0));

    writeln!(first.stdin.as_mut().unwrap()).unwrap();
    wait_for(&worker, &id, Some(70.0));
    worker.send(r#"{"type":"test"}"#).unwrap();
    wait_for(&worker, &id, Some(14.0));
    wait_for(&worker, &id, Some(70.0));
    assert!(first.wait().unwrap().success());
    wait_for(&worker, &id, None);

    // A brand new process arrives during an existing ducking event.
    worker.send(r#"{"type":"test"}"#).unwrap();
    let mut second = launch();
    wait_for(&worker, &id, Some(16.0));
    // Promote the app to a trigger mid-test. Even if a saved target rule
    // still exists for the same app, it must be restored immediately.
    let mut trigger = Settings::default().profiles.remove(0).triggers.remove(0);
    trigger.id = id.clone();
    trigger.name = settings.profile().targets[0].name.clone();
    settings.profiles[0].triggers.push(trigger);
    worker
        .send(&json!({"type":"save","settings":settings}).to_string())
        .unwrap();
    wait_for(&worker, &id, Some(80.0));
    assert_eq!(worker.frame()["testing"], true);
    worker.send(r#"{"type":"enable","enabled":false}"#).unwrap();
    wait_for(&worker, &id, Some(80.0));
    assert!(second.wait().unwrap().success());
    drop(worker);
    fs::remove_file(dir.join("settings.json")).unwrap();
    fs::remove_dir(dir).unwrap();
}
