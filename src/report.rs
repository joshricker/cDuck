// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Export a deliberately small projection of the native snapshot. Never export
//! the original frame, raw errors or data supplied by the webview.
use serde_json::Value;
use std::{ffi::OsString, fmt::Write, fs, os::windows::ffi::OsStringExt, path::PathBuf};
use windows::{
    Win32::{Foundation::HWND, UI::Controls::Dialogs::*},
    core::{PWSTR, w},
};

fn allowed<'a>(field: &Value, choices: &'a [&str]) -> &'a str {
    choices
        .iter()
        .copied()
        .find(|s| Some(*s) == field.as_str())
        .unwrap_or("unknown")
}

fn reading(field: &Value, unit: &str) -> String {
    field
        .as_f64()
        .map_or_else(|| "-".into(), |n| format!("{n:.0}{unit}"))
}

fn text(frame: &Value) -> Option<String> {
    let d = frame.get("diagnostics")?;
    let mut out = format!("cDuck v{} diagnostics\n", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(
        out,
        "State: {} | reduction {} | preview {} | push to talk {}",
        allowed(
            &d["phase"],
            &["paused", "listening", "attack", "ducked", "hold", "release"]
        ),
        reading(&frame["reduction"], "%"),
        frame["testing"] == true,
        frame["pushToTalkHeld"] == true
    );
    out.push_str("\nTriggers\n");
    for (i, t) in d["triggers"].as_array()?.iter().enumerate() {
        let _ = writeln!(
            out,
            "{}. {} | {} | enabled {} | active {} | level {} | threshold {} | reduction {}",
            i + 1,
            allowed(&t["mode"], &["session", "isolated", "direct", "input"]),
            allowed(
                &t["status"],
                &[
                    "offline",
                    "muted",
                    "starting",
                    "error",
                    "live",
                    "unavailable"
                ]
            ),
            t["enabled"] == true,
            t["active"] == true,
            reading(&t["levelDb"], " dB"),
            reading(&t["thresholdDb"], " dB"),
            reading(&t["reduction"], "%")
        );
    }
    out.push_str("\nPlayback sessions\n");
    for (i, s) in d["sessions"].as_array()?.iter().enumerate() {
        let _ = writeln!(
            out,
            "{}. {} | active {} | muted {} | peak {} | original {} | current {}",
            i + 1,
            allowed(
                &s["role"],
                &["trigger", "target", "excluded", "disabled", "other"]
            ),
            s["active"] == true,
            s["muted"] == true,
            reading(&s["peakDb"], " dB"),
            reading(&s["original"], "%"),
            reading(&s["current"], "%")
        );
    }
    out.push_str("\nDevices\n");
    for d in d["devices"].as_array()? {
        let _ = writeln!(
            out,
            "{} | default {}",
            allowed(&d["kind"], &["input", "output"]),
            d["isDefault"] == true
        );
    }
    out.push_str("\nRecent events (time relative to most recent event)\n");
    let events = d["events"].as_array()?;
    let last = events.first().and_then(|v| v["time"].as_u64()).unwrap_or(0);
    for e in events {
        let action = allowed(
            &e["action"],
            &[
                "Trigger started",
                "Trigger stopped",
                "Ducking started",
                "Hold started",
                "Fading back",
                "Ducking ended",
                "Ducking paused",
                "Ducking enabled",
                "Push to talk pressed",
                "Push to talk released",
                "Preview started",
                "Preview ended",
                "Profile changed",
                "Output connected",
                "Output disconnected",
                "Input connected",
                "Input disconnected",
                "Default input changed",
                "Default output changed",
            ],
        );
        let offset = last.saturating_sub(e["time"].as_u64().unwrap_or(last));
        let _ = write!(out, "-{offset} ms | {action}");
        if e["thresholdDb"].is_number() {
            let _ = write!(
                out,
                " | level {} | threshold {} | reduction {}",
                reading(&e["levelDb"], " dB"),
                reading(&e["thresholdDb"], " dB"),
                reading(&e["reduction"], "%")
            );
        }
        out.push('\n');
    }
    Some(out.replace('\n', "\r\n"))
}

// None indicates cancellation. The user selects the destination using Windows.
pub fn save(owner: HWND, frame: &Value) -> Option<bool> {
    let Some(body) = text(frame) else {
        return Some(false);
    };
    let mut name = [0u16; 32768];
    for (dest, ch) in name.iter_mut().zip("cDuck-diagnostics.txt".encode_utf16()) {
        *dest = ch;
    }
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: w!("Text files (*.txt)\0*.txt\0"),
        lpstrTitle: w!("Save cDuck diagnostics"),
        lpstrDefExt: w!("txt"),
        lpstrFile: PWSTR(name.as_mut_ptr()),
        nMaxFile: name.len() as u32,
        Flags: OFN_NOCHANGEDIR
            | OFN_OVERWRITEPROMPT
            | OFN_PATHMUSTEXIST
            | OFN_DONTADDTORECENT
            | OFN_EXPLORER,
        ..Default::default()
    };
    // SAFETY: The dialog is modal and all strings and the output buffer live
    // for the duration of the call. The window is owned by the desktop thread.
    unsafe {
        if !GetSaveFileNameW(&mut dialog).as_bool() {
            return (CommDlgExtendedError().0 != 0).then_some(false);
        }
    }
    let len = name.iter().position(|n| *n == 0).unwrap_or(0);
    let path = PathBuf::from(OsString::from_wide(&name[..len]));
    Some(
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
            && fs::write(path, body).is_ok(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn report_excludes_names_ids_timestamps_and_arbitrary_error_text() {
        let frame = json!({"error":"secret path", "sources":[{"id":"secret"}],
            "diagnostics":{"phase":"ducked",
            "devices":[{"kind":"input","name":"secret mic"}],
            "triggers":[{"mode":"direct","name":"secret","status":"secret error","levelDb":-26,"thresholdDb":-38}],
            "sessions":[{"name":"secret.exe","role":"target","device":"secret","original":90,"current":18}],
            "events":[{"time":123456789,"action":"Trigger started","name":"secret"},
                       {"time":123456700,"action":"secret","levelDb":"secret"}]}});
        let s = text(&frame).unwrap();
        assert!(
            s.contains("Trigger started")
                && s.contains("-89 ms")
                && s.contains("-26 dB")
                && s.contains("90%")
        );
        assert!(!s.contains("secret") && !s.contains("123456"));
        assert!(text(&Value::Null).is_none());
    }
}
