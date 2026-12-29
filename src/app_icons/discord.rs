// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Discord's per-user installation keeps a shortcut icon and versioned
//! executables. Read only these known files when a session cannot supply one.

use std::{fs, os::windows::fs::MetadataExt, path::Path};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

pub(super) fn client(id: &str) -> Option<&'static str> {
    match id {
        "app:discord.exe" => Some("Discord"),
        "app:discordptb.exe" => Some("DiscordPTB"),
        "app:discordcanary.exe" => Some("DiscordCanary"),
        _ => None,
    }
}

fn regular(path: &Path, directory: bool) -> bool {
    fs::symlink_metadata(path).is_ok_and(|info| {
        info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
            && if directory {
                info.is_dir()
            } else {
                info.is_file()
            }
    })
}

fn version(name: &str) -> Option<[u32; 3]> {
    let mut parts = name.strip_prefix("app-")?.split('.');
    let numbers = [
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ];
    parts.next().is_none().then_some(numbers)
}

pub(super) fn installed(local: &Path, client: &'static str) -> Option<String> {
    let root = local.join(client);
    // Check ancestors from the drive down so a junction cannot redirect
    // the fallback to an unrelated directory or a network share.
    if !super::local_drive(local)
        || !root
            .ancestors()
            .collect::<Vec<_>>()
            .iter()
            .rev()
            .all(|p| regular(p, true))
    {
        return None;
    }
    let icon = root.join("app.ico");
    if regular(&icon, false)
        && let Some(image) = super::extract(&icon)
    {
        return Some(image);
    }
    // Squirrel may retain several builds. Compare numeric versions and
    // skip partially installed updates. Never recursively scan the folder.
    let exe = format!("{client}.exe");
    let (_, path) = fs::read_dir(root)
        .ok()?
        .take(128)
        .flatten()
        .filter_map(|entry| {
            let version = version(entry.file_name().to_str()?)?;
            let folder = entry.path();
            let path = folder.join(&exe);
            (regular(&folder, true) && regular(&path, false)).then_some((version, path))
        })
        .max_by_key(|(version, _)| *version)?;
    super::extract(&path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_discord_channels_can_request_installed_icons() {
        for product in ["Discord", "DiscordPTB", "DiscordCanary"] {
            let id = format!("app:{}.exe", product.to_ascii_lowercase());
            assert_eq!(client(&id), Some(product));
        }
        for id in [
            "app:discordfake.exe",
            "app:../discord.exe",
            "app:discord.exe:other",
            "discord.exe",
        ] {
            assert_eq!(client(id), None);
        }
        assert!(version("app-1.0.10") > version("app-1.0.9"));
        for name in ["app-1.2", "app-1.2.3.0", "app-1.2.3-tmp", "cache-1.2.3"] {
            assert!(version(name).is_none());
        }
    }

    #[test]
    fn reads_a_local_shortcut_icon_or_versioned_client_without_a_call() {
        let local = std::env::temp_dir().join(format!("cduck-icons-{}", std::process::id()));
        fs::create_dir(&local).unwrap();
        let client = local.join("DiscordPTB");
        fs::create_dir(&client).unwrap();
        assert!(installed(&local, "DiscordPTB").is_none());
        fs::write(client.join("app.ico"), include_bytes!("../../ui/duck.ico")).unwrap();
        assert!(installed(&local, "DiscordPTB").is_some());
        assert!(installed(&local, "Discord").is_none());
        fs::remove_file(client.join("app.ico")).unwrap();
        for name in ["app-1.0.9", "app-1.0.10", "app-1.0.11"] {
            fs::create_dir(client.join(name)).unwrap();
        }
        fs::write(client.join("app-1.0.9/DiscordPTB.exe"), []).unwrap();
        fs::copy(
            std::env::current_exe().unwrap(),
            client.join("app-1.0.10/DiscordPTB.exe"),
        )
        .unwrap();
        assert!(installed(&local, "DiscordPTB").is_some());
        fs::remove_dir_all(local).unwrap();
    }
}
