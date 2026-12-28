// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Profile files carry one audio profile, never desktop preferences, volume
//! recovery data or startup settings. Only the native file picker supplies paths.
use crate::config::{MAX_PROFILE_NAME, MAX_PROFILES, Profile, Settings};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::{Read, Write},
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{Foundation::HWND, UI::Controls::Dialogs::*},
    core::{PWSTR, w},
};

const FORMAT: &str = "cDuck-profile";
const VERSION: u32 = 1;
const MAX_BYTES: usize = 1024 * 1024;
const TOO_BIG: &str = "Choose a cDuck profile no larger than 1 MB.";
const FULL: &str = "You already have 32 profiles. Delete a profile before importing another.";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    format: String,
    version: u32,
    profile: Profile,
}

// A suggested filename must not introduce directories, drive names or
// reserved DOS device names. The actual profile name stays in the JSON.
fn suggested_name(profile: &Profile) -> String {
    let safe = profile
        .name
        .replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_");
    format!("cDuck-{}.json", safe.trim())
}

fn choose(owner: HWND, save_as: Option<&str>) -> Result<Option<PathBuf>, String> {
    let mut name = [0u16; 32768];
    if let Some(suggested) = save_as {
        for (dest, c) in name.iter_mut().zip(suggested.encode_utf16()) {
            *dest = c;
        }
    }
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: w!("cDuck profiles (*.json)\0*.json\0"),
        lpstrTitle: if save_as.is_some() {
            w!("Export cDuck profile")
        } else {
            w!("Import cDuck profile")
        },
        lpstrDefExt: w!("json"),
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
                Err("Windows could not open the profile file picker.".into())
            };
        }
    }
    let end = name.iter().position(|n| *n == 0).unwrap_or(0);
    let path = PathBuf::from(OsString::from_wide(&name[..end]));
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
    {
        return Err("Choose a file ending in .json.".into());
    }
    Ok(Some(path))
}

fn validate(profile: &Profile) -> Result<(), String> {
    // Apply exactly the same binding, ID and audio limits as settings.json.
    profile.validate().map_err(|e| e.to_string())?;
    let names = profile
        .triggers
        .iter()
        .map(|t| &t.name)
        .chain(profile.targets.iter().map(|t| &t.name))
        .chain(profile.exclusions.iter().map(|s| &s.name));
    for name in names {
        if name.trim().is_empty() || name.contains(char::is_control) {
            return Err("This profile contains an invalid audio source name.".into());
        }
    }
    Ok(())
}

fn encode(profile: &Profile) -> Result<Vec<u8>, String> {
    validate(profile)?;
    let doc = Document {
        format: FORMAT.into(),
        version: VERSION,
        profile: profile.clone(),
    };
    let bytes = serde_json::to_vec_pretty(&doc).map_err(|_| "Could not prepare the profile.")?;
    if bytes.len() > MAX_BYTES {
        return Err(TOO_BIG.into());
    }
    Ok(bytes)
}

fn read_profile(path: &Path) -> Result<Profile, String> {
    let mut bytes = Vec::new();
    let file = File::open(path).map_err(|_| "Could not open the profile file.")?;
    file.take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read the profile file.")?;
    decode(&bytes)
}

fn decode(bytes: &[u8]) -> Result<Profile, String> {
    if bytes.len() > MAX_BYTES {
        return Err(TOO_BIG.into());
    }
    let doc: Document =
        serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
            .map_err(|_| "Choose a valid cDuck profile exported from the Profiles menu.")?;
    if doc.format != FORMAT || doc.version != VERSION {
        return Err("This version of cDuck cannot read that profile format.".into());
    }
    validate(&doc.profile)?;
    Ok(doc.profile)
}

fn write_profile(path: &Path, bytes: &[u8]) -> Result<(), String> {
    // An overwrite still needs confirmation in the Save dialog. Also protect
    // settings.json, volumes.json and unrelated JSON files from a mistaken pick.
    if path
        .try_exists()
        .map_err(|_| "Cannot access that location.")?
        && read_profile(path).is_err()
    {
        return Err(
            "That file is not a cDuck profile. Choose a new filename to preserve it.".into(),
        );
    }
    let temp = path.with_file_name(format!(".cDuck-profile-{}.tmp", std::process::id()));
    let mut file =
        File::create_new(&temp).map_err(|_| "Cannot save here. Choose a writable folder.")?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    if result.and_then(|_| fs::rename(&temp, path)).is_err() {
        let _ = fs::remove_file(temp);
        return Err("Could not save the profile. Check file permissions and free space.".into());
    }
    Ok(())
}

/// Returns false when the user cancels.
pub fn export(owner: HWND, profile: &Profile) -> Result<bool, String> {
    let bytes = encode(profile)?;
    let Some(path) = choose(owner, Some(&suggested_name(profile)))? else {
        return Ok(false);
    };
    write_profile(&path, &bytes)?;
    Ok(true)
}

fn unique_name(settings: &Settings, name: &str) -> String {
    let base = name.trim();
    let mut candidate = base.to_owned();
    let mut number = 2;
    while settings
        .profiles
        .iter()
        .any(|p| p.name.trim().to_lowercase() == candidate.to_lowercase())
    {
        let suffix = format!(" ({number})");
        let prefix: String = base.chars().take(MAX_PROFILE_NAME - suffix.len()).collect();
        candidate = format!("{}{suffix}", prefix.trim_end());
        number += 1;
    }
    candidate
}

/// Prepare a preview. Reading a file never changes the active audio profile.
pub fn import(owner: HWND, settings: &Settings) -> Result<Option<Profile>, String> {
    if settings.profiles.len() >= MAX_PROFILES {
        return Err(FULL.into());
    }
    let Some(path) = choose(owner, None)? else {
        return Ok(None);
    };
    let mut profile = read_profile(&path)?;
    profile.name = unique_name(settings, &profile.name);
    Ok(Some(profile))
}

/// Commit only after preview confirmation. The existing active index is
/// deliberately preserved, so imported microphone settings remain inactive.
pub fn add(settings: &Settings, mut profile: Profile) -> Result<Settings, String> {
    if settings.profiles.len() >= MAX_PROFILES {
        return Err(FULL.into());
    }
    profile.name = unique_name(settings, &profile.name);
    validate(&profile)?;
    let mut next = settings.clone();
    next.profiles.push(profile);
    next.validate().map_err(|e| e.to_string())?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::{Mode, OutputRole, OutputRule, SoundStyle, Source, Target, UpdateMode},
        push_to_talk::Binding,
    };
    use serde_json::{Value, json};

    #[test]
    fn round_trip_includes_audio_and_key_settings_only() {
        let mut profile = Settings::default().profiles.remove(0);
        profile.name = "🦆 Équipe".into();
        profile.mode = Mode::Selected;
        profile.push_to_talk = Some(Binding {
            key: 5,
            ctrl: false,
            shift: true,
            alt: false,
        });
        profile.triggers[1].id = "input:headset".into();
        profile.triggers[1].direct_input = true;
        profile.triggers[0].reduction = Some(64);
        profile.targets.push(Target {
            id: "app:game.exe".into(),
            name: "Game.exe".into(),
            enabled: true,
            min: 10,
            max: 75,
            threshold_db: -60,
        });
        profile.exclusions.push(Source {
            id: "system".into(),
            name: "System sounds".into(),
        });
        let bytes = encode(&profile).unwrap();
        let doc: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            doc,
            json!({"format": FORMAT, "version": VERSION, "profile": profile})
        );
        assert_eq!(decode(&bytes).unwrap(), profile);
        assert_eq!(
            decode(&[b"\xef\xbb\xbf".as_slice(), &bytes].concat()).unwrap(),
            profile
        );
    }

    #[test]
    fn adding_an_import_keeps_active_profile_microphone_and_desktop_preferences_unchanged() {
        let current = Settings {
            light_theme: true,
            updates: UpdateMode::Manual,
            sound_style: SoundStyle::Original,
            toggle_sounds: false,
            output_switching: true,
            output_rules: vec![OutputRule {
                id: "output:private-device".into(),
                name: "Private headset".into(),
                role: Some(OutputRole::Headset),
                enabled: true,
                profile: Some(0),
            }],
            ..Settings::default()
        };
        let exported = String::from_utf8(encode(current.profile()).unwrap()).unwrap();
        assert!(!exported.contains("outputRules"));
        assert!(!exported.contains("outputSwitching"));
        assert!(!exported.contains("\"role\""));
        assert!(!exported.contains("private-device"));
        assert!(!exported.contains("Private headset"));
        let mut incoming = current.profile().clone();
        incoming.name = "default".into();
        incoming.triggers[1].direct_input = true;
        let next = add(&current, incoming.clone()).unwrap();
        assert_eq!(next.profile(), current.profile());
        assert!(!next.profile().triggers[1].direct_input);
        assert!(next.profiles[1].triggers[1].direct_input);
        assert_eq!(next.profiles[1].name, "default (2)");
        assert_eq!(
            add(&next, incoming).unwrap().profiles[2].name,
            "default (3)"
        );
        let mut unchanged = next;
        unchanged.profiles.pop();
        assert_eq!(current, unchanged);
    }

    #[test]
    fn collision_suffixes_fit_and_full_profiles_are_preserved() {
        let mut settings = Settings::default();
        settings.profiles[0].name = "ä".repeat(MAX_PROFILE_NAME);
        let incoming = settings.profile().clone();
        let result = add(&settings, incoming.clone()).unwrap();
        assert_eq!(result.profiles[1].name.chars().count(), MAX_PROFILE_NAME);
        assert!(result.profiles[1].name.ends_with(" (2)"));
        settings.profiles.resize(MAX_PROFILES, incoming.clone());
        assert_eq!(add(&settings, incoming).unwrap_err(), FULL);
        assert_eq!(settings.profiles.len(), MAX_PROFILES);
    }

    #[test]
    fn imported_push_to_talk_cannot_take_over_the_global_shortcut() {
        let mut current = Settings::default();
        current.toggle_key.key = b'K';
        let mut incoming = current.profile().clone();
        incoming.push_to_talk = Some(current.toggle_key);
        let profile = decode(&encode(&incoming).unwrap()).unwrap();
        assert!(
            add(&current, profile.clone())
                .unwrap_err()
                .contains("push to talk")
        );
        assert_eq!(current.profiles.len(), 1);
        current.hotkey = false;
        assert_eq!(add(&current, profile).unwrap().profiles.len(), 2);
    }

    #[test]
    fn invalid_documents_cannot_bypass_normal_audio_validation() {
        let settings = Settings::default();
        let bytes = encode(settings.profile()).unwrap();
        let document: Value = serde_json::from_slice(&bytes).unwrap();
        for (pointer, value) in [
            ("/version", json!(2)),
            ("/format", json!("other")),
            ("/profile/reduction", json!(101)),
            ("/profile/triggers/0/name", json!("bad\nname")),
            ("/profile/triggers/0/id", json!("app:../game.exe")),
            ("/profile/triggers/0/id", json!("input:default")),
            (
                "/profile/pushToTalk",
                json!({"key":1, "ctrl":false, "alt":false, "shift":false}),
            ),
        ] {
            let mut bad = document.clone();
            *bad.pointer_mut(pointer).unwrap() = value;
            assert!(
                decode(&serde_json::to_vec(&bad).unwrap()).is_err(),
                "{pointer}"
            );
        }
        let mut bad = document.clone();
        bad["outputRules"] = json!([]);
        assert!(decode(&serde_json::to_vec(&bad).unwrap()).is_err());
        let mut bad = document;
        bad["startWithWindows"] = true.into();
        assert!(decode(&serde_json::to_vec(&bad).unwrap()).is_err());
        assert!(decode(&serde_json::to_vec(&settings).unwrap()).is_err());
        assert!(decode(b"{").is_err());
        assert_eq!(decode(&vec![b' '; MAX_BYTES + 1]).unwrap_err(), TOO_BIG);
    }

    #[test]
    fn write_read_and_protect_unrelated_files() {
        let dir = std::env::temp_dir().join(format!("cDuck-profile-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut profile = Settings::default().profiles.remove(0);
        profile.name = r"Gaming / Home\Office: ?".into();
        let file = dir.join(suggested_name(&profile));
        assert_eq!(file.parent(), Some(dir.as_path()));
        write_profile(&file, &encode(&profile).unwrap()).unwrap();
        assert_eq!(read_profile(&file).unwrap(), profile);
        profile.reduction = 45;
        write_profile(&file, &encode(&profile).unwrap()).unwrap();
        assert_eq!(read_profile(&file).unwrap(), profile);
        let other = dir.join("settings.json");
        fs::write(&other, b"existing settings").unwrap();
        assert!(write_profile(&other, &encode(&profile).unwrap()).is_err());
        assert_eq!(fs::read(&other).unwrap(), b"existing settings");
        fs::remove_file(&other).unwrap();
        fs::remove_file(&file).unwrap();
        fs::remove_dir(&dir).unwrap();
    }
}
