// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! A release is first recorded after its settings backup succeeds. Dismissing
//! What's New is a separate step so tray startup and crashes cannot consume it.
use crate::updates::version;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};
use windows::{
    Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW},
    core::{GUID, HSTRING},
};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const STATE: &str = "versions.json";

#[derive(Deserialize, Serialize)]
struct Release {
    version: String,
    seen: bool,
}

fn read(dir: &Path) -> io::Result<Option<Release>> {
    match fs::read(dir.join(STATE)) {
        // This file contains no preferences. If damaged, recover the version
        // hint from settings.json just as for a pre-marker installation.
        Ok(bytes) => Ok(serde_json::from_slice::<Release>(&bytes)
            .ok()
            .filter(|state| version(&state.version).is_some())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

// Stage in the same directory and flush before publishing. A crash can leave
// a unique temp file but cannot make a partial backup look complete.
fn publish(path: &Path, bytes: &[u8], replace: bool) -> io::Result<()> {
    let temp = path.with_file_name(format!(".cDuck-{:?}.tmp", GUID::new()?));
    let mut file = fs::File::create_new(&temp)?;
    let written = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    let result = written.and_then(|_| {
        let mut flags = MOVEFILE_WRITE_THROUGH;
        if replace {
            flags |= MOVEFILE_REPLACE_EXISTING;
        }
        // SAFETY: Both paths are live nul-terminated strings for this call.
        // Windows refuses to replace even a racing destination for a backup.
        unsafe {
            MoveFileExW(
                &HSTRING::from(temp.as_os_str()),
                &HSTRING::from(path.as_os_str()),
                flags,
            )
            .map_err(io::Error::from)
        }
    });
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

/// Called before replacing cDuck.exe and again on first launch. The latter
/// also covers manual upgrades and updates from older versions of cDuck.
pub fn backup_for(dir: &Path, target: &str) -> io::Result<()> {
    if version(target).is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid release version.",
        ));
    }
    let bytes = match fs::read(dir.join("settings.json")) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let stem = format!("settings.before-v{target}");
    let mut path = dir.join(format!("{stem}.json"));
    let mut suffix = 0;
    while path.try_exists()? {
        // Reuse an identical snapshot after a retry. If settings changed in
        // the meantime, keep both snapshots without touching any older file.
        let info = path.symlink_metadata()?;
        if !info.is_file() {
            return Err(io::Error::other(
                "The settings backup path is not a regular file.",
            ));
        }
        if info.len() == bytes.len() as u64 && fs::read(&path)? == bytes {
            return Ok(());
        }
        suffix += 1;
        path = dir.join(format!("{stem}.{suffix}.json"));
    }
    publish(&path, &bytes, false)
}

fn record(dir: &Path, seen: bool) -> io::Result<()> {
    let release = Release {
        version: CURRENT.into(),
        seen,
    };
    publish(&dir.join(STATE), &serde_json::to_vec(&release)?, true)
}

/// Returns true until the user dismisses the current release's What's New.
pub fn prepare(dir: &Path) -> io::Result<bool> {
    let settings = dir.join("settings.json");
    let existing = settings.try_exists()?;
    let last = read(dir)?;
    if let Some(state) = &last {
        // A rollback must not mark a later release as seen.
        if version(&state.version) > version(CURRENT) {
            return Ok(false);
        }
        if existing && state.version == CURRENT {
            return Ok(!state.seen);
        }
    }
    if !existing {
        // An empty data directory gets first-run setup. Its first settings
        // save will include the current version.
        if last.is_some() {
            record(dir, true)?;
        }
        return Ok(false);
    }
    if last.is_none() {
        // --settings may already have created a current preferences file.
        // Unmarked files from older cDuck builds still get a full snapshot.
        let json: serde_json::Value = serde_json::from_slice(&fs::read(settings)?)?;
        if json["savedVersion"].as_str().and_then(version) >= version(CURRENT) {
            return Ok(false);
        }
    }
    backup_for(dir, CURRENT)?;
    record(dir, false)?;
    Ok(true)
}

pub fn acknowledge(dir: &Path) -> io::Result<()> {
    if read(dir)?.is_some_and(|state| state.version == CURRENT && !state.seen) {
        record(dir, true)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(test: impl FnOnce(&Path)) {
        let dir = std::env::temp_dir().join(format!("cduck-upgrade-{:?}", GUID::new().unwrap()));
        fs::create_dir(&dir).unwrap();
        test(&dir);
        for entry in fs::read_dir(&dir).unwrap() {
            fs::remove_file(entry.unwrap().path()).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn fresh_settings_and_rollbacks_skip_upgrade_work() {
        scratch(|dir| {
            backup_for(dir, CURRENT).unwrap();
            assert!(!prepare(dir).unwrap());
            assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
            crate::config::Settings::default().save(dir).unwrap();
            assert!(!prepare(dir).unwrap());
            let future = r#"{"version":"999.1.0","seen":false}"#;
            fs::write(dir.join(STATE), future).unwrap();
            assert!(!prepare(dir).unwrap());
            acknowledge(dir).unwrap();
            assert_eq!(fs::read_to_string(dir.join(STATE)).unwrap(), future);
            assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
        });
    }

    #[test]
    fn damaged_marker_recovers_from_versioned_settings_after_interrupted_install() {
        scratch(|dir| {
            let old = r#"{"savedVersion":"0.9.8"}"#;
            fs::write(dir.join("settings.json"), old).unwrap();
            backup_for(dir, CURRENT).unwrap();
            fs::write(dir.join(STATE), "{").unwrap();
            assert!(prepare(dir).unwrap());
            assert_eq!(fs::read_dir(dir).unwrap().count(), 3);
            assert_eq!(read(dir).unwrap().unwrap().version, CURRENT);
            acknowledge(dir).unwrap();
            assert!(!prepare(dir).unwrap());
        });
    }

    #[test]
    fn legacy_settings_are_preserved_verbatim_and_notice_waits_for_dismissal() {
        scratch(|dir| {
            let old = "{\r\n  \"unknown\": \"☀\"\r\n}\r\n";
            let path = dir.join("settings.json");
            let backup = dir.join(format!("settings.before-v{CURRENT}.json"));
            fs::write(&path, old).unwrap();
            assert!(prepare(dir).unwrap());
            assert_eq!(fs::read_to_string(&path).unwrap(), old);
            fs::write(path, "{}").unwrap();
            assert!(prepare(dir).unwrap());
            acknowledge(dir).unwrap();
            assert!(!prepare(dir).unwrap());
            assert_eq!(fs::read_to_string(backup).unwrap(), old);
            assert_eq!(fs::read_dir(dir).unwrap().count(), 3);
        });
    }

    #[test]
    fn installer_retry_reuses_identical_backup_and_preserves_different_ones() {
        scratch(|dir| {
            let path = dir.join("settings.json");
            fs::write(&path, "{}").unwrap();
            backup_for(dir, CURRENT).unwrap();
            backup_for(dir, CURRENT).unwrap();
            fs::write(path, "{ }").unwrap();
            assert!(prepare(dir).unwrap());
            let stem = format!("settings.before-v{CURRENT}");
            let original = dir.join(format!("{stem}.json"));
            assert!(publish(&original, b"must not overwrite", false).is_err());
            assert_eq!(fs::read(original).unwrap(), b"{}");
            assert_eq!(
                fs::read(dir.join(format!("{stem}.1.json"))).unwrap(),
                b"{ }"
            );
            assert_eq!(fs::read_dir(dir).unwrap().count(), 4);
        });
    }

    #[test]
    fn a_failed_snapshot_does_not_advance_the_marker() {
        scratch(|dir| {
            let old = r#"{"version":"0.9.9","seen":true}"#;
            fs::write(dir.join(STATE), old).unwrap();
            fs::write(dir.join("settings.json"), "{}").unwrap();
            for bad in ["../escape", "+1.2.3", r"1.2.3\file", "1.0", "1.0.2-rc"] {
                assert_eq!(
                    backup_for(dir, bad).unwrap_err().kind(),
                    io::ErrorKind::InvalidInput
                );
            }
            let blocker = dir.join(format!("settings.before-v{CURRENT}.json"));
            fs::create_dir(&blocker).unwrap();
            assert!(prepare(dir).is_err());
            assert_eq!(fs::read_to_string(dir.join(STATE)).unwrap(), old);
            fs::remove_dir(&blocker).unwrap();
            assert!(prepare(dir).unwrap());
        });
    }
}
