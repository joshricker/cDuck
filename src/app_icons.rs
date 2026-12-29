// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Resolve icons on a separate thread. Only live processes and a small set
//! of known Discord installs can supply files, never paths from profiles.
//! The desktop receives only app IDs and newly encoded, fixed-size PNGs.

mod discord;

use crate::{audio::Monitor, config::Profile};
use base64::prelude::*;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf, Prefix},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Graphics::Gdi::{
            BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
            DeleteDC, GdiFlush, SelectObject,
        },
        Storage::FileSystem::GetDriveTypeW,
        UI::{
            Shell::{ExtractIconExW, SHDefExtractIconW},
            WindowsAndMessaging::{DI_NORMAL, DrawIconEx, HICON},
        },
    },
    core::{HSTRING, Owned},
};

const MAX_APPS: usize = 64;
const RETRY: Duration = Duration::from_secs(30);
const SIZE: usize = 64;
const PIXEL_BYTES: usize = SIZE * SIZE * 4;
// None means a configured Discord client without a live playback session.
type Apps = BTreeMap<String, Option<PathBuf>>;
type Latest = Arc<Mutex<Option<Value>>>;

pub struct Requests(mpsc::SyncSender<Apps>);
pub struct Icons(Latest);

impl Requests {
    pub fn scan(&self, monitor: &Monitor, profile: &Profile) {
        let mut apps = Apps::new();
        for meter in monitor.sources() {
            if let Some(path) = &meter.executable {
                apps.entry(meter.id.clone())
                    .or_insert_with(|| Some(path.clone()));
                if apps.len() == MAX_APPS {
                    break;
                }
            }
        }
        // Discord can close its last audio session between calls. A stored
        // app ID can opt into a fixed lookup but cannot supply a filename.
        for id in profile
            .triggers
            .iter()
            .map(|t| &t.id)
            .chain(profile.targets.iter().map(|t| &t.id))
            .chain(profile.exclusions.iter().map(|s| &s.id))
        {
            if apps.len() < MAX_APPS && discord::client(id).is_some() {
                apps.entry(id.clone()).or_insert(None);
            }
        }
        // Never wait for disk I/O. A skipped batch is retried at the next scan.
        let _ = self.0.try_send(apps);
    }
}

impl Icons {
    // Replace the whole webview map on a change, including when all apps close.
    // In the tray only the latest replacement is retained.
    pub fn updates(&self) -> Option<Value> {
        self.0.lock().ok()?.take()
    }
}

pub fn start() -> (Requests, Icons) {
    let (sender, receiver) = mpsc::sync_channel(1);
    let latest = Latest::default();
    let result = latest.clone();
    // Failure to start the optional worker leaves the built-in app glyphs.
    // Dropping the sender ends the thread without delaying volume restoration.
    let _ = thread::Builder::new()
        .name("cDuck icons".into())
        .spawn(move || {
            let mut cache = Cache::default();
            for apps in receiver {
                if let Some(update) = cache.refresh(apps, Instant::now(), lookup)
                    && let Ok(mut slot) = result.lock()
                {
                    *slot = Some(update);
                }
            }
        });
    (Requests(sender), Icons(latest))
}

#[derive(Default)]
struct Cache {
    apps: Apps,
    images: serde_json::Map<String, Value>,
    next_retry: Option<Instant>,
}

impl Cache {
    fn refresh(
        &mut self,
        apps: Apps,
        now: Instant,
        load: impl Fn(&str, Option<&Path>) -> Option<String>,
    ) -> Option<Value> {
        let retry = self.next_retry.is_some_and(|at| now >= at);
        if self.apps == apps && !retry {
            return None;
        }
        let previous = self.images.len();
        self.images.retain(|id, _| apps.contains_key(id));
        let mut changed = previous != self.images.len();
        for (id, path) in &apps {
            if self.apps.get(id) == Some(path) && (!retry || self.images.contains_key(id)) {
                continue;
            }
            if let Some(image) = load(id, path.as_deref()) {
                if self.images.get(id).and_then(Value::as_str) != Some(&image) {
                    self.images.insert(id.clone(), image.into());
                    changed = true;
                }
            } else {
                changed |= self.images.remove(id).is_some();
            }
        }
        // Transient failures (e.g. an updater replacing a locked file) get
        // another chance even if the session and path remain unchanged.
        if apps.len() == self.images.len() {
            self.next_retry = None;
        } else if retry || self.next_retry.is_none() {
            self.next_retry = Some(now + RETRY);
        }
        self.apps = apps;
        changed.then(|| Value::Object(self.images.clone()))
    }
}

fn local_drive(path: &Path) -> bool {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    if !path.is_absolute() {
        return false;
    }
    let root = HSTRING::from(format!("{}:\\", char::from(letter)));
    // SAFETY: The drive root is a live null-terminated string. Accept local
    // removable, fixed, optical and RAM drives, never network drive mappings.
    matches!(unsafe { GetDriveTypeW(&root) }, 2 | 3 | 5 | 6)
}

fn local_exe(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        && local_drive(path)
}

fn lookup(id: &str, executable: Option<&Path>) -> Option<String> {
    if let Some(image) = executable.filter(|p| local_exe(p)).and_then(extract) {
        return Some(image);
    }
    let client = discord::client(id)?;
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    discord::installed(&local, client)
}

fn extract(path: &Path) -> Option<String> {
    let path = HSTRING::from(path.as_os_str());
    let mut icon = HICON::default();
    // SAFETY: The local file path and output slot live through the call.
    // LOWORD requests enough pixels for a 24px avatar on scaled displays.
    let result = unsafe { SHDefExtractIconW(&path, 0, 0, Some(&mut icon), None, SIZE as u32) };
    if result.is_ok()
        && !icon.is_invalid()
        && let Some(image) = encode(unsafe { Owned::new(icon) })
    {
        return Some(image);
    }

    // Some legacy executables supply only a usable small image.
    let mut large = HICON::default();
    let mut small = HICON::default();
    // SAFETY: Each slot receives at most one owned handle. Adopt both
    // before rendering so the unused handle is also destroyed.
    let icons = unsafe {
        ExtractIconExW(&path, 0, Some(&mut large), Some(&mut small), 1);
        [Owned::new(large), Owned::new(small)]
    };
    icons
        .into_iter()
        .filter(|icon| !icon.is_invalid())
        .find_map(encode)
}

fn encode(icon: Owned<HICON>) -> Option<String> {
    let pixels = render(*icon)?;
    if pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        return None;
    }
    png_url(SIZE as u32, SIZE as u32, &pixels)
}

pub(crate) fn png_url(width: u32, height: u32, pixels: &[u8]) -> Option<String> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(pixels).ok()?;
    writer.finish().ok()?;
    Some(format!(
        "data:image/png;base64,{}",
        BASE64_STANDARD.encode(bytes)
    ))
}

fn render(icon: HICON) -> Option<Vec<u8>> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE as i32,
            biHeight: -(SIZE as i32), // Top-down BGRA.
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: The memory DC and bitmap are private to this thread. Each draw
    // uses the exact dimensions above. Flush GDI before reading the bitmap
    // or reusing its memory, and deselect it before its owner deletes it.
    unsafe {
        let bitmap =
            Owned::new(CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?);
        if bits.is_null() {
            return None;
        }
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let previous = SelectObject(dc, (*bitmap).into());
        let draw = |color: u8| {
            bits.write_bytes(color, PIXEL_BYTES);
            DrawIconEx(dc, 0, 0, icon, SIZE as i32, SIZE as i32, 0, None, DI_NORMAL).ok()?;
            GdiFlush().ok().ok()?;
            Some(std::slice::from_raw_parts(bits.cast::<u8>(), PIXEL_BYTES).to_vec())
        };
        let mut result = None;
        if !previous.is_invalid() {
            if let Some(mut black) = draw(0)
                && let Some(white) = draw(255)
            {
                rgba(&mut black, &white);
                result = Some(black);
            }
            SelectObject(dc, previous);
        }
        let _ = DeleteDC(dc);
        result
    }
}

// Drawing against black and white recovers opacity even for classic icons
// with a 1-bit mask and no alpha channel. PNG uses straight RGBA.
fn rgba(black: &mut [u8], white: &[u8]) {
    let (black, _) = black.as_chunks_mut::<4>();
    let (white, _) = white.as_chunks::<4>();
    for (pixel, light) in black.iter_mut().zip(white) {
        let alpha = 255 - light[0].saturating_sub(pixel[0]);
        pixel.swap(0, 2);
        if alpha != 0 {
            for c in &mut pixel[..3] {
                *c = ((u32::from(*c) * 255 + u32::from(alpha) / 2) / u32::from(alpha)).min(255)
                    as u8;
            }
        }
        pixel[3] = alpha;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{Meter, Output};
    use serde_json::json;

    fn empty_profile() -> Profile {
        let mut profile = crate::config::Settings::default().profiles.remove(0);
        profile.triggers.clear();
        profile
    }

    #[test]
    fn png_has_straight_alpha_for_legacy_and_blended_icons() {
        let mut black = [0, 0, 0, 0, 25, 35, 65, 0, 16, 64, 128, 128];
        let white = [255, 255, 255, 0, 25, 35, 65, 0, 143, 191, 255, 128];
        rgba(&mut black, &white);
        assert_eq!(black, [0, 0, 0, 0, 65, 35, 25, 255, 255, 128, 32, 128]);
    }

    #[test]
    fn extracts_a_transparent_png_from_our_own_windows_test_binary() {
        use std::time::{Duration, Instant};
        let (requests, icons) = start();
        let mut monitor = Monitor::default();
        let mut meter = Meter::simulated("app:test.exe", "test.exe", 0.0);
        meter.executable = Some(std::env::current_exe().unwrap());
        monitor.playback.push(Output {
            id: "test".into(),
            name: "speaker".into(),
            sessions: Ok(vec![meter]),
        });
        let next = || {
            let start = Instant::now();
            loop {
                if let Some(update) = icons.updates() {
                    return update;
                }
                assert!(start.elapsed() < Duration::from_secs(5));
                thread::sleep(Duration::from_millis(5));
            }
        };
        requests.scan(&monitor, &empty_profile());
        let frame = next();
        assert_eq!(frame.as_object().unwrap().len(), 1);
        let image = frame["app:test.exe"].as_str().unwrap();
        let data = BASE64_STANDARD
            .decode(image.strip_prefix("data:image/png;base64,").unwrap())
            .unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(data))
            .read_info()
            .unwrap();
        let mut bytes = [0; PIXEL_BYTES];
        let frame = reader.next_frame(&mut bytes).unwrap();
        assert_eq!((frame.width, frame.height), (64, 64));
        assert_eq!(frame.color_type, png::ColorType::Rgba);
        let (pixels, _) = bytes.as_chunks::<4>();
        assert!(pixels.iter().any(|p| p[3] == 0));
        assert!(pixels.iter().any(|p| p[3] == 255));
        assert!(icons.updates().is_none());
        monitor.playback.clear();
        requests.scan(&monitor, &empty_profile());
        assert_eq!(next(), json!({}));
    }

    #[test]
    fn rejects_network_device_relative_and_non_executable_paths() {
        for path in [
            r"\\server\share\game.exe",
            r"\\.\C:\game.exe",
            r"C:game.exe",
            r"\foo.exe",
            "game.exe",
            r"C:\Game\readme.txt",
        ] {
            assert!(!local_exe(Path::new(path)));
        }
    }

    #[test]
    fn sessions_are_deduplicated_and_requests_are_bounded() {
        let (sender, receiver) = mpsc::sync_channel(1);
        let requests = Requests(sender);
        let mut monitor = Monitor::default();
        let sessions = (0..(MAX_APPS + 8) * 2)
            .map(|index| {
                let name = format!("game{}.exe", index / 2);
                let mut meter = Meter::simulated(&format!("app:{name}"), &name, 0.);
                meter.executable = Some(PathBuf::from(r"C:\games").join(name));
                meter
            })
            .collect();
        monitor.playback.push(Output {
            id: "test".into(),
            name: "speaker".into(),
            sessions: Ok(sessions),
        });
        requests.scan(&monitor, &empty_profile());
        requests.scan(&monitor, &empty_profile());
        let apps = receiver.try_recv().unwrap();
        assert_eq!(apps.len(), MAX_APPS);
        assert!(apps.contains_key("app:game0.exe"));
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn one_snapshot_per_change_for_hits_misses_replacements_and_removals() {
        let mut cache = Cache::default();
        let now = Instant::now();
        let apps = Apps::from([
            ("app:game.exe".into(), Some(r"C:\private\game.exe".into())),
            ("app:other.exe".into(), Some(r"C:\private\other.exe".into())),
        ]);
        let update = cache.refresh(apps.clone(), now, |_, path| {
            path.unwrap().ends_with("game.exe").then(|| "icon".into())
        });
        assert_eq!(update, Some(json!({"app:game.exe":"icon"})));
        assert!(
            cache
                .refresh(apps.clone(), now, |_, _| panic!("repeated lookup"))
                .is_none()
        );
        let mut changed = apps;
        changed.insert(
            "app:game.exe".into(),
            Some(r"C:\private\v2\game.exe".into()),
        );
        let update = cache.refresh(changed, now, |_, _| Some("new".into()));
        assert_eq!(update, Some(json!({"app:game.exe":"new"})));
        assert_eq!(
            cache.refresh(Apps::new(), now, |_, _| unreachable!()),
            Some(json!({}))
        );
    }

    #[test]
    fn failed_paths_retry_without_reloading_hits_or_posting_duplicate_frames() {
        let mut cache = Cache::default();
        let apps = Apps::from([
            ("app:game.exe".into(), Some(r"C:\private\game.exe".into())),
            ("app:other.exe".into(), Some(r"C:\private\other.exe".into())),
        ]);
        let now = Instant::now();
        cache.refresh(apps.clone(), now, |id, _| {
            (id == "app:game.exe").then(|| "game".into())
        });
        assert!(
            cache
                .refresh(apps.clone(), now + RETRY / 2, |_, _| panic!("too soon"))
                .is_none()
        );
        assert!(
            cache
                .refresh(apps.clone(), now + RETRY, |id, _| {
                    assert_eq!(id, "app:other.exe");
                    None
                })
                .is_none()
        );
        let update = cache.refresh(apps.clone(), now + RETRY * 2, |id, _| {
            assert_eq!(id, "app:other.exe");
            Some("ready".into())
        });
        assert_eq!(
            update,
            Some(json!({"app:game.exe":"game", "app:other.exe":"ready"}))
        );
        assert!(
            cache
                .refresh(apps, now + RETRY * 3, |_, _| panic!("unexpected reload"))
                .is_none()
        );
    }

    #[test]
    fn discord_prefers_current_session_and_falls_back_between_calls() {
        let (sender, receiver) = mpsc::sync_channel(1);
        let requests = Requests(sender);
        let mut monitor = Monitor::default();
        let mut profile = crate::config::Settings::default().profiles.remove(0);
        profile.triggers[0].name = r"C:\private\untrusted.exe".into();
        requests.scan(&monitor, &profile);
        let idle = receiver.try_recv().unwrap();
        assert_eq!(idle, Apps::from([("app:discord.exe".into(), None)]));
        let mut meter = Meter::simulated("app:discord.exe", "Discord.exe", 0.);
        meter.executable = Some(std::env::current_exe().unwrap());
        monitor.playback.push(Output {
            id: "test".into(),
            name: "Speaker".into(),
            sessions: Ok(vec![meter]),
        });
        requests.scan(&monitor, &profile);
        let live = receiver.try_recv().unwrap();
        assert_eq!(
            live["app:discord.exe"],
            Some(std::env::current_exe().unwrap())
        );
        let mut cache = Cache::default();
        let now = Instant::now();
        cache.refresh(idle.clone(), now, |_, _| None);
        assert!(cache.refresh(live, now, lookup).is_some());
        assert_eq!(
            cache.refresh(idle, now, |_, path| {
                assert_eq!(path, None);
                Some("fallback".into())
            }),
            Some(json!({"app:discord.exe":"fallback"}))
        );
    }
}
