// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Blocking network work for the updater thread. No browser state, credentials,
//! device details or user settings are sent to GitHub.
use serde::Deserialize;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Networking::WinHttp::*,
        Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash},
    },
    core::{HSTRING, w},
};

const METADATA_LIMIT: usize = 512 * 1024;
const ZIP_LIMIT: usize = 64 * 1024 * 1024;
const INVALID: &str = "The GitHub release information is incomplete or invalid.";
const NETWORK: &str = "Could not reach GitHub securely. Check your connection and try again.";
const MISMATCH: &str = "The update did not match the published size or checksum. Please try again.";

#[derive(Clone, Debug)]
pub(super) struct Release {
    pub(super) version: String,
    path: String,
    size: usize,
    digest: [u8; 32],
}

#[derive(Deserialize)]
struct Metadata {
    draft: bool,
    prerelease: bool,
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: usize,
    browser_download_url: String,
    digest: Option<String>,
}

pub(crate) fn version(input: &str) -> Option<[u32; 3]> {
    let mut parts = input.split('.');
    let mut numbers = [0; 3];
    for n in &mut numbers {
        let part = parts.next()?;
        if (part.len() > 1 && part.starts_with('0')) || !part.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        *n = part.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}

fn release(data: &[u8], current: &str) -> Result<Option<Release>, String> {
    let meta: Metadata = serde_json::from_slice(data).map_err(|_| INVALID)?;
    if meta.draft || meta.prerelease {
        return Ok(None);
    }
    let next = meta.tag_name.strip_prefix('v').ok_or(INVALID)?;
    if version(next).ok_or(INVALID)? <= version(current).ok_or(INVALID)? {
        return Ok(None);
    }
    let name = format!("cDuck-v{next}-windows-x64.zip");
    let path = format!("/joshricker/cDuck/releases/download/v{next}/{name}");
    let mut matching = meta.assets.iter().filter(|a| a.name == name);
    let asset = matching.next().ok_or(INVALID)?;
    if matching.next().is_some()
        || asset.state != "uploaded"
        || !(1..=ZIP_LIMIT).contains(&asset.size)
        || asset.browser_download_url != format!("https://github.com{path}")
    {
        return Err(INVALID.into());
    }
    // Pin the digest from the API response when offering the update. Never
    // replace it with the checksum of a different download under the same tag.
    let hex = asset
        .digest
        .as_deref()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(INVALID)?;
    let mut digest = [0; 32];
    for (i, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|_| INVALID)?;
    }
    Ok(Some(Release {
        version: next.to_owned(),
        path,
        size: asset.size,
        digest,
    }))
}

pub(super) fn check(current: &str) -> Result<Option<Release>, String> {
    let data = get(
        "api.github.com",
        "/repos/joshricker/cDuck/releases/latest",
        METADATA_LIMIT,
    )?;
    release(&data, current)
}

pub(super) fn download(release: &Release) -> Result<Vec<u8>, String> {
    let bytes = get("github.com", &release.path, release.size)?;
    verify(release, &bytes)?;
    Ok(bytes)
}

fn verify(release: &Release, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() != release.size {
        return Err(MISMATCH.into());
    }
    let mut hash = [0; 32];
    // SAFETY: The system SHA-256 pseudo-handle needs no cleanup. Buffers are
    // disjoint, bounded and live until this synchronous call returns.
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut hash) };
    if status.is_err() || hash != release.digest {
        return Err(MISMATCH.into());
    }
    Ok(())
}

struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> Result<Self, String> {
        if raw.is_null() {
            Err(NETWORK.into())
        } else {
            Ok(Self(raw))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: Each non-null synchronous WinHTTP handle has a single owner.
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

fn asset_redirect(url: &str) -> Option<(&str, &str)> {
    let target = url.strip_prefix("https://")?;
    let (host, path) = target.split_at(target.find('/')?);
    matches!(
        host,
        "release-assets.githubusercontent.com" | "objects.githubusercontent.com"
    )
    .then_some((host, path))
}

fn get(host: &str, path: &str, limit: usize) -> Result<Vec<u8>, String> {
    let started = Instant::now();
    let mut status = 0u32;
    let mut len = size_of::<u32>() as u32;
    // SAFETY: Calls are synchronous. Strings and result buffers live through
    // each call, and handles close in reverse order even on failure.
    let session;
    let connection;
    let request;
    unsafe {
        session = Handle::new(WinHttpOpen(
            w!("cDuck"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            None,
            None,
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 5000, 10000, 10000, 15000).map_err(|_| NETWORK)?;
        connection = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), 443, 0))?;
        request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &HSTRING::from(path),
            None,
            None,
            null(),
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH,
        ))?;
        let disable =
            WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS;
        WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&disable.to_ne_bytes()),
        )
        .map_err(|_| NETWORK)?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(|_| NETWORK)?;
        WinHttpReceiveResponse(request.0, null_mut()).map_err(|_| NETWORK)?;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            None,
            Some((&raw mut status).cast()),
            &mut len,
            null_mut(),
        )
        .map_err(|_| NETWORK)?;
    }
    match status {
        200 => {}
        301 | 302 | 303 | 307 | 308 if host == "github.com" => {
            // GitHub redirects public release downloads to a short-lived URL.
            // Allow only one HTTPS hop to GitHub storage, never on API calls.
            let mut location = [0u16; 8192];
            let mut len = size_of_val(&location) as u32;
            // SAFETY: WinHTTP accepts the available buffer length in bytes.
            unsafe {
                WinHttpQueryHeaders(
                    request.0,
                    WINHTTP_QUERY_LOCATION,
                    None,
                    Some(location.as_mut_ptr().cast()),
                    &mut len,
                    null_mut(),
                )
                .map_err(|_| NETWORK)?;
            }
            let url = String::from_utf16(&location[..len as usize / 2]).map_err(|_| INVALID)?;
            let (host, path) = asset_redirect(&url).ok_or(INVALID)?;
            return get(host, path, limit);
        }
        403 | 429 => return Err("GitHub declined the request. Try again later.".into()),
        _ => return Err(format!("GitHub returned HTTP {status}. Try again later.")),
    }
    let mut data = Vec::new();
    let mut buf = [0u8; 32 * 1024];
    loop {
        if started.elapsed() > Duration::from_secs(120) {
            return Err("The update request timed out. Please try again.".into());
        }
        let mut count = 0;
        // SAFETY: The number requested is the exact size of the writable buffer.
        unsafe {
            WinHttpReadData(
                request.0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut count,
            )
            .map_err(|_| NETWORK)?;
        }
        if count == 0 {
            return Ok(data);
        }
        if data.len() + count as usize > limit {
            return Err(INVALID.into());
        }
        data.extend_from_slice(&buf[..count as usize]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn metadata(tag: &str) -> Value {
        let name = format!("cDuck-{tag}-windows-x64.zip");
        json!({
            "draft": false, "prerelease": false, "tag_name": tag,
            "assets": [{
                "name": name, "size": 3, "state": "uploaded",
                "browser_download_url": format!("https://github.com/joshricker/cDuck/releases/download/{tag}/{name}"),
                "digest": "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
            }]
        })
    }

    fn parse(data: &Value) -> Result<Option<Release>, String> {
        release(&serde_json::to_vec(data).unwrap(), "0.9.9")
    }

    #[test]
    fn offers_only_newer_stable_versions() {
        for tag in ["v0.10.0", "v0.9.10", "v1.0.0"] {
            assert_eq!(parse(&metadata(tag)).unwrap().unwrap().version, &tag[1..]);
        }
        for tag in ["v0.9.9", "v0.9.8", "v0.8.99"] {
            assert!(parse(&metadata(tag)).unwrap().is_none());
        }
        for key in ["draft", "prerelease"] {
            let mut data = metadata("v1.0.0");
            data[key] = true.into();
            assert!(parse(&data).unwrap().is_none());
        }
        for tag in [
            "1.0.0",
            "v1.0",
            "v1.0.0.0",
            "v1.0.0-beta",
            "v01.0.0",
            "v+1.0.0",
            "v1.2.4294967296",
            "v1.2.3/file",
            "v1..3",
        ] {
            assert!(parse(&metadata(tag)).is_err(), "{tag}");
        }
    }

    #[test]
    fn invalid_or_ambiguous_asset_is_never_offered() {
        let valid = metadata("v1.0.0");
        for (field, value) in [
            ("state", json!("starter")),
            ("name", json!("cDuck-v1.0.0-source.zip")),
            ("size", json!(0)),
            ("size", json!(ZIP_LIMIT + 1)),
            ("digest", Value::Null),
            ("digest", json!("sha256:deadbeef")),
            ("digest", json!(format!("sha256:{}", "+1".repeat(32)))),
            (
                "browser_download_url",
                json!("https://github.com/other/repo/releases/asset.zip"),
            ),
        ] {
            let mut data = valid.clone();
            data["assets"][0][field] = value;
            assert!(parse(&data).is_err(), "{field}");
        }
        let mut duplicate = valid.clone();
        duplicate["assets"]
            .as_array_mut()
            .unwrap()
            .push(valid["assets"][0].clone());
        assert!(parse(&duplicate).is_err());
    }

    #[test]
    fn only_github_asset_storage_can_receive_a_redirect() {
        assert_eq!(
            asset_redirect("https://release-assets.githubusercontent.com/download?token=test"),
            Some((
                "release-assets.githubusercontent.com",
                "/download?token=test"
            ))
        );
        for bad in [
            "http://objects.githubusercontent.com/file",
            "/file",
            "https://release-assets.githubusercontent.com.example.org/file",
            "https://objects.githubusercontent.com@localhost/file",
        ] {
            assert!(asset_redirect(bad).is_none());
        }
    }

    #[test]
    fn windows_hash_checks_pinned_checksum_and_size() {
        let offer = parse(&metadata("v1.0.0")).unwrap().unwrap();
        verify(&offer, b"abc").unwrap();
        assert!(verify(&offer, b"abd").is_err());
        assert!(verify(&offer, b"ab").is_err());
    }

    #[test]
    #[ignore = "downloads the latest public cDuck Windows ZIP from GitHub without executing it"]
    fn github_download_and_verify() {
        use crate::{
            config::UpdateMode,
            updates::{Status, Updater},
        };
        // Simulate an older client even if this build is ahead of GitHub.
        let offer = check("0.0.0").unwrap().unwrap();
        let mut updater = Updater::new();
        updater.status = Status::Available(offer);
        assert!(!updater.tick(UpdateMode::Manual));
        assert!(!updater.tick(UpdateMode::Check));
        assert!(updater.tick(UpdateMode::Download));
        let start = Instant::now();
        while updater.pending.is_some() {
            assert!(start.elapsed() < Duration::from_secs(150));
            std::thread::sleep(Duration::from_millis(50));
            updater.tick(UpdateMode::Download);
        }
        assert!(!updater.tick(UpdateMode::Download));
        let Status::Ready(version, image) = &updater.status else {
            panic!("Update verification failed: {}", updater.snapshot());
        };
        println!(
            "Verified cDuck v{version} ({} bytes extracted)",
            image.len()
        );
    }
}
