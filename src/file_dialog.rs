// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Only the native picker can supply new paths to the desktop.
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows::{
    Win32::{Foundation::HWND, UI::Controls::Dialogs::*},
    core::{PCWSTR, PWSTR, w},
};

pub fn sound(owner: HWND, enabled: bool) -> Result<Option<PathBuf>, String> {
    choose(
        owner,
        if enabled {
            w!("Choose On sound")
        } else {
            w!("Choose Off sound")
        },
        w!(
            "Sound files (*.wav, *.mp3, *.ogg)\0*.wav;*.mp3;*.ogg\0WAV (*.wav)\0*.wav\0MP3 (*.mp3)\0*.mp3\0Ogg (*.ogg)\0*.ogg\0"
        ),
        PCWSTR::null(),
        None,
    )
}

pub fn profile(owner: HWND, save_as: Option<&str>) -> Result<Option<PathBuf>, String> {
    let Some(path) = choose(
        owner,
        if save_as.is_some() {
            w!("Export cDuck profile")
        } else {
            w!("Import cDuck profile")
        },
        w!("cDuck profiles (*.json)\0*.json\0"),
        w!("json"),
        save_as,
    )?
    else {
        return Ok(None);
    };
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
    {
        return Err("Choose a file ending in .json.".into());
    }
    Ok(Some(path))
}

fn choose(
    owner: HWND,
    title: PCWSTR,
    filter: PCWSTR,
    extension: PCWSTR,
    save_as: Option<&str>,
) -> Result<Option<PathBuf>, String> {
    let mut name = [0u16; 32768];
    if let Some(suggested) = save_as {
        for (dest, c) in name.iter_mut().zip(suggested.encode_utf16()) {
            *dest = c;
        }
    }
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: filter,
        lpstrTitle: title,
        lpstrDefExt: extension,
        lpstrFile: PWSTR(name.as_mut_ptr()),
        nMaxFile: name.len() as u32,
        Flags: OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | OFN_DONTADDTORECENT
            | OFN_EXPLORER
            | OFN_HIDEREADONLY
            | if save_as.is_some() {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    // SAFETY: This is a synchronous modal dialog on the owner thread. All
    // strings and its bounded file buffer remain live until the call returns.
    unsafe {
        let ok = if save_as.is_some() {
            GetSaveFileNameW(&mut dialog)
        } else {
            GetOpenFileNameW(&mut dialog)
        };
        if !ok.as_bool() {
            return if CommDlgExtendedError().0 == 0 {
                Ok(None)
            } else {
                Err("Windows could not open the file picker.".into())
            };
        }
    }
    let end = name.iter().position(|n| *n == 0).unwrap_or(0);
    Ok(Some(PathBuf::from(OsString::from_wide(&name[..end]))))
}
