// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! One optional shortcut in the current user's Windows Startup folder.
//! The shortcut itself is the setting. Normal launches never recreate it.
use serde_json::{Value, json};
use std::{
    env,
    ffi::OsString,
    fs, io,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile, STGM_READ,
        },
        UI::Shell::{
            FOLDERID_Startup, IShellLinkW, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath, SLGP_RAWPATH,
            ShellLink,
        },
    },
    core::{HSTRING, Interface},
};

// Also identifies shortcuts we own. Never replace or delete a different
// shortcut that happens to have the same filename.
const DESCRIPTION: &str = "Start cDuck when you sign in to Windows";

fn shortcut_path() -> io::Result<PathBuf> {
    // SAFETY: No token selects this user. Copy the returned path before
    // freeing the shell's allocation. Looking it up does not create a folder.
    let directory = unsafe {
        let raw = SHGetKnownFolderPath(&FOLDERID_Startup, KF_FLAG_DONT_VERIFY, None)?;
        let path = OsString::from_wide(raw.as_wide());
        CoTaskMemFree(Some(raw.0.cast()));
        path
    };
    Ok(PathBuf::from(directory).join("cDuck.lnk"))
}

fn link() -> io::Result<IShellLinkW> {
    // SAFETY: The desktop thread has initialized COM for WebView2.
    Ok(unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)? })
}

fn from_buffer(value: &[u16]) -> OsString {
    let end = value.iter().position(|&c| c == 0).unwrap_or(value.len());
    OsString::from_wide(&value[..end])
}

fn target(path: &Path) -> io::Result<Option<PathBuf>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
        Ok(metadata) if !metadata.is_file() => {
            return Err(io::Error::other(
                "The Startup folder already contains another item named cDuck.lnk.",
            ));
        }
        Ok(_) => {}
    }
    let shortcut = link()?;
    let file: IPersistFile = shortcut.cast()?;
    let mut description = [0u16; 256];
    let mut executable = [0u16; 260];
    // SAFETY: Load reads the file without launching or resolving it. The
    // bindings pass the size of each buffer. File metadata is optional.
    unsafe {
        file.Load(&HSTRING::from(path), STGM_READ)?;
        shortcut.GetDescription(&mut description)?;
        if from_buffer(&description) != DESCRIPTION {
            return Err(io::Error::other(
                "A different cDuck.lnk already exists in your Startup folder.",
            ));
        }
        shortcut.GetPath(&mut executable, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
    }
    Ok(Some(from_buffer(&executable).into()))
}

fn change(path: &Path, exe: &Path, enabled: bool) -> io::Result<()> {
    let previous = target(path)?;
    if !enabled {
        if previous.is_some() {
            fs::remove_file(path)?;
        }
        return Ok(());
    }
    if previous.as_deref() == Some(exe) {
        return Ok(());
    }
    let shortcut = link()?;
    let file: IPersistFile = shortcut.cast()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    // SAFETY: The target is our own absolute executable path, passed as a
    // path, without a shell command or arguments. All strings live through
    // their calls. Save a complete replacement before changing an older link.
    let temp = path.with_file_name(format!("cDuck-{:?}.tmp", windows::core::GUID::new()?));
    let saved = unsafe {
        shortcut.SetPath(&HSTRING::from(exe))?;
        shortcut.SetDescription(&HSTRING::from(DESCRIPTION))?;
        file.Save(&HSTRING::from(temp.as_path()), false)
    };
    let result = saved
        .map_err(io::Error::from)
        .and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

pub fn set_enabled(enabled: bool) -> io::Result<()> {
    change(&shortcut_path()?, &env::current_exe()?, enabled)
}

fn read_status(path: &Path, exe: &Path) -> io::Result<Value> {
    let current = target(path)?;
    Ok(json!({
        "enabled": current.is_some(),
        "moved": current.is_some_and(|old| old != exe),
        "temporary": exe.starts_with(env::temp_dir()),
        "error": "",
    }))
}

pub fn status() -> Value {
    let read = || read_status(&shortcut_path()?, &env::current_exe()?);
    read().unwrap_or_else(|e| {
        json!({
            "enabled": false, "moved": false, "temporary": false,
            "error": format!("Cannot check the Startup shortcut. {e}")
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::{GUID, init_sta};

    #[test]
    fn startup_shortcut_is_opt_in_reusable_and_removable() {
        let _apartment = init_sta().unwrap();
        // Use real shell links only in a private test folder, never Startup.
        let dir = env::temp_dir().join(format!("cDuck startup {:?}", GUID::new().unwrap()));
        let path = dir.join("cDuck.lnk");
        let first = dir.join("Older copy").join("cDuck.exe");
        let current = dir.join("Café 2").join("cDuck.exe");
        assert_eq!(read_status(&path, &current).unwrap()["enabled"], false);
        change(&path, &first, false).unwrap();
        assert!(!dir.exists());
        change(&path, &first, true).unwrap();
        assert_eq!(target(&path).unwrap().as_deref(), Some(first.as_path()));
        assert_eq!(read_status(&path, &current).unwrap()["moved"], true);
        change(&path, &current, true).unwrap();
        change(&path, &current, true).unwrap();
        assert_eq!(target(&path).unwrap(), Some(current.clone()));
        let state = read_status(&path, &current).unwrap();
        assert_eq!(state["enabled"], true);
        assert_eq!(state["moved"], false);
        assert_eq!(state["temporary"], true);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        change(&path, &current, false).unwrap();
        assert_eq!(target(&path).unwrap(), None);
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn leave_unrelated_shortcuts_untouched() {
        let _apartment = init_sta().unwrap();
        let path = env::temp_dir().join(format!("Other-{:?}.lnk", GUID::new().unwrap()));
        let exe = env::current_exe().unwrap();
        let other = link().unwrap();
        let file: IPersistFile = other.cast().unwrap();
        // SAFETY: Create a temporary link with no cDuck description.
        unsafe {
            other.SetPath(&HSTRING::from(exe.as_path())).unwrap();
            file.Save(&HSTRING::from(path.as_path()), false).unwrap();
        }
        let contents = fs::read(&path).unwrap();
        for enabled in [true, false] {
            assert!(change(&path, &exe, enabled).is_err());
            assert_eq!(fs::read(&path).unwrap(), contents);
        }
        fs::remove_file(path).unwrap();
    }
}
