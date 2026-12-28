// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Portable Windows install. Only the executable is replaced. No elevation,
//! shell commands or ZIP-supplied paths are used for staging.
use super::VERSION;
use std::{
    env, fs, io,
    io::{Cursor, Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::Path,
    process::{self, Command},
};
use windows::{
    Win32::{
        Foundation::WAIT_OBJECT_0,
        Storage::FileSystem::{
            FILE_SHARE_READ, GetFileVersionInfoSizeW, GetFileVersionInfoW, MoveFileW,
            VS_FIXEDFILEINFO, VerQueryValueW,
        },
        System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    },
    core::{HSTRING, Owned, w},
};

const MAX_IMAGE: u64 = 64 * 1024 * 1024;
const INVALID: &str = "This archive does not contain the expected Windows x64 build.";
const PARENT: &str = "CDUCK_UPDATE_PARENT";

pub(super) fn extract(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| INVALID)?;
    // Never unpack general entries, even if the archive also contains docs.
    let file = archive.by_name("cDuck.exe").map_err(|_| INVALID)?;
    let size = file.size();
    if !file.is_file() || file.encrypted() || !(64..=MAX_IMAGE).contains(&size) {
        return Err(INVALID.into());
    }
    let mut image = Vec::new();
    file.take(MAX_IMAGE + 1)
        .read_to_end(&mut image)
        .map_err(|_| INVALID)?;
    if image.len() != size as usize || !image.starts_with(b"MZ") {
        return Err(INVALID.into());
    }
    let pe = u32::from_le_bytes(image[60..64].try_into().unwrap()) as usize;
    if image.get(pe..pe.saturating_add(6)) != Some(b"PE\0\0\x64\x86") {
        return Err(INVALID.into());
    }
    Ok(image)
}

fn version_matches(path: &Path, version: &str) -> bool {
    let path = HSTRING::from(path.as_os_str());
    // SAFETY: Win32 writes to a bounded caller-owned buffer. The root version
    // record points into that buffer and is copied before the buffer is freed.
    unsafe {
        let len = GetFileVersionInfoSizeW(&path, None);
        if len == 0 || len > 1024 * 1024 {
            return false;
        }
        let mut buffer = vec![0u8; len as usize];
        let mut record = std::ptr::null_mut();
        let mut size = 0;
        if GetFileVersionInfoW(&path, None, len, buffer.as_mut_ptr().cast()).is_err()
            || !VerQueryValueW(buffer.as_ptr().cast(), w!("\\"), &mut record, &mut size).as_bool()
            || record.is_null()
            || (size as usize) < size_of::<VS_FIXEDFILEINFO>()
        {
            return false;
        }
        let info = record.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        let ms = info.dwProductVersionMS;
        let ls = info.dwProductVersionLS;
        info.dwSignature == 0xfeef04bd
            && ls & 0xffff == 0
            && format!("{}.{}.{}", ms >> 16, ms & 0xffff, ls >> 16) == version
    }
}

// MoveFileW fails if the destination already exists. In particular we must
// never replace an unrelated file just because it has our backup name.
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    // SAFETY: Both paths refer to live, nul-terminated wide strings.
    unsafe {
        MoveFileW(
            &HSTRING::from(from.as_os_str()),
            &HSTRING::from(to.as_os_str()),
        )
        .map_err(io::Error::from)
    }
}

fn replace(
    exe: &Path,
    staged: &Path,
    launch: impl FnOnce() -> io::Result<()>,
) -> Result<(), String> {
    let backup = exe.with_file_name(format!("cDuck-v{VERSION}.exe.bak"));
    let recover =
        || format!("Could not restore cDuck.exe. Your original is in cDuck-v{VERSION}.exe.bak.");
    move_new(exe, &backup).map_err(|_| format!(
        "Cannot move cDuck.exe. Check folder permissions and move any existing cDuck-v{VERSION}.exe.bak first."
    ))?;
    if move_new(staged, exe).is_err() {
        move_new(&backup, exe).map_err(|_| recover())?;
        return Err("Could not install the update. The original was restored.".into());
    }
    if launch().is_err() {
        move_new(exe, staged)
            .and_then(|_| move_new(&backup, exe))
            .map_err(|_| recover())?;
        return Err("Could not launch the update. The original was restored.".into());
    }
    Ok(())
}

pub(super) fn restart(version: &str, image: &[u8]) -> Result<(), String> {
    let exe = env::current_exe().map_err(|_| "Cannot find cDuck.exe.")?;
    if !exe
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("cDuck.exe"))
    {
        return Err("For a renamed executable, update manually from GitHub.".into());
    }
    let staged = exe.with_file_name(format!(".cDuck-{}.tmp", process::id()));
    let mut file = fs::File::create_new(&staged).map_err(
        |_| "Cannot stage an update here. Move cDuck to a writable folder or update manually.",
    )?;
    let written = file.write_all(image).and_then(|_| file.sync_all());
    drop(file);
    let result = if written.is_err() {
        Err("Could not save the update. Check free space and folder permissions.".into())
    } else if !version_matches(&staged, version) {
        Err("The downloaded build failed version or integrity checks.".into())
    } else {
        replace(&exe, &staged, || {
            // Verify the final path and deny writes and renames through launch.
            // Keep reads bounded even if a different file appears during staging.
            let file = fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ.0)
                .open(&exe)?;
            let mut installed = Vec::new();
            (&file)
                .take(image.len() as u64 + 1)
                .read_to_end(&mut installed)?;
            if installed != image {
                return Err(io::Error::other("Update verification failed."));
            }
            Command::new(&exe)
                .env(PARENT, process::id().to_string())
                .spawn()
                .map(|_| ())
        })
    };
    if result.is_err() {
        let _ = fs::remove_file(staged);
    }
    result
}

// Wait before claiming the single-instance event. The old controller finishes
// restoring volumes, releases its mutex and exits normally during this wait.
pub fn wait_for_previous() -> io::Result<()> {
    let Some(pid) = env::var(PARENT).ok().and_then(|s| s.parse::<u32>().ok()) else {
        return Ok(());
    };
    // SAFETY: Only wait rights are requested. The handle is scoped to this call.
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let parent = Owned::new(handle);
            if WaitForSingleObject(*parent, 30000) != WAIT_OBJECT_0 {
                return Err(io::Error::other(
                    "The previous cDuck is still closing. Reopen cDuck.exe when it exits.",
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_restart_restores_original_and_existing_backups_are_never_overwritten() {
        let dir = env::temp_dir().join(format!("cduck-swap-{}", process::id()));
        fs::create_dir(&dir).unwrap();
        let app = dir.join("cDuck.exe");
        let next = dir.join("staged");
        let backup = dir.join(format!("cDuck-v{VERSION}.exe.bak"));
        fs::write(&app, b"original").unwrap();
        fs::write(&next, b"new").unwrap();
        assert!(replace(&app, &next, || Err(io::Error::other("failed launch"))).is_err());
        assert_eq!(fs::read(&app).unwrap(), b"original");
        assert_eq!(fs::read(&next).unwrap(), b"new");
        assert!(!backup.exists());
        replace(&app, &next, || Ok(())).unwrap();
        assert_eq!(fs::read(&backup).unwrap(), b"original");
        assert_eq!(fs::read(&app).unwrap(), b"new");
        assert!(replace(&app, &next, || panic!()).is_err());
        assert_eq!(fs::read(&backup).unwrap(), b"original");
        fs::remove_file(app).unwrap();
        fs::remove_file(backup).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn rejects_malformed_and_nested_images() {
        assert!(extract(b"bad archive").is_err());
        for path in ["../cDuck.exe", "docs/cDuck.exe", "cDuck.exe"] {
            let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
            writer
                .start_file(path, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(&[0u8; 128]).unwrap();
            let archive = writer.finish().unwrap().into_inner();
            assert!(extract(&archive).is_err());
        }
    }
}
