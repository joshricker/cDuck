// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Resolve icons on a separate thread. The audio thread only offers paths
//! discovered from live processes, never strings from profiles or the webview.
//! The desktop receives only app IDs and newly encoded, fixed-size PNGs.

use crate::audio::Monitor;
use base64::prelude::*;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf, Prefix},
    sync::{Arc, Mutex, mpsc},
    thread,
};
use windows::{
    Win32::{
        Graphics::Gdi::{
            BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
            DeleteDC, GdiFlush, SelectObject,
        },
        Storage::FileSystem::GetDriveTypeW,
        UI::{
            Shell::ExtractIconExW,
            WindowsAndMessaging::{DI_NORMAL, DrawIconEx, HICON},
        },
    },
    core::{HSTRING, Owned},
};

const MAX_APPS: usize = 64;
const SIZE: usize = 32;
const PIXEL_BYTES: usize = SIZE * SIZE * 4;
type Apps = BTreeMap<String, PathBuf>;
type Latest = Arc<Mutex<Option<Value>>>;

pub struct Requests(mpsc::SyncSender<Apps>);
pub struct Icons(Latest);

impl Requests {
    pub fn scan(&self, monitor: &Monitor) {
        let mut apps = Apps::new();
        for meter in monitor.sources() {
            if let Some(path) = &meter.executable {
                apps.entry(meter.id.clone()).or_insert_with(|| path.clone());
                if apps.len() == MAX_APPS {
                    break;
                }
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
                if let Some(update) = cache.refresh(apps, extract)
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
}

impl Cache {
    fn refresh(&mut self, apps: Apps, extract: impl Fn(&Path) -> Option<String>) -> Option<Value> {
        if self.apps == apps {
            return None;
        }
        self.images.retain(|id, _| apps.contains_key(id));
        for (id, path) in &apps {
            // Cache misses too. Retry when the app reconnects or its path changes.
            if self.apps.get(id) != Some(path) {
                self.images.remove(id);
                if let Some(image) = extract(path) {
                    self.images.insert(id.clone(), image.into());
                }
            }
        }
        self.apps = apps;
        Some(Value::Object(self.images.clone()))
    }
}

fn local_exe(path: &Path) -> bool {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return false;
    }
    let root = HSTRING::from(format!("{}:\\", char::from(letter)));
    // SAFETY: The drive root is a live null-terminated string. Accept local
    // removable, fixed, optical and RAM drives, never network drive mappings.
    matches!(unsafe { GetDriveTypeW(&root) }, 2 | 3 | 5 | 6)
}

fn extract(path: &Path) -> Option<String> {
    if !local_exe(path) {
        return None;
    }
    let path = HSTRING::from(path.as_os_str());
    let mut icon = HICON::default();
    // SAFETY: Extract one embedded resource from an absolute executable path
    // into a single handle. Owned releases the icon with DestroyIcon.
    let count = unsafe { ExtractIconExW(&path, 0, Some(&mut icon), None, 1) };
    if count != 1 || icon.is_invalid() {
        return None;
    }
    let icon = unsafe { Owned::new(icon) };
    let pixels = render(*icon)?;
    if pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        return None;
    }
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, SIZE as u32, SIZE as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&pixels).ok()?;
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
        requests.scan(&monitor);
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
        assert_eq!((frame.width, frame.height), (32, 32));
        assert_eq!(frame.color_type, png::ColorType::Rgba);
        let (pixels, _) = bytes.as_chunks::<4>();
        assert!(pixels.iter().any(|p| p[3] == 0));
        assert!(pixels.iter().any(|p| p[3] == 255));
        assert!(icons.updates().is_none());
        monitor.playback.clear();
        requests.scan(&monitor);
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
        requests.scan(&monitor);
        requests.scan(&monitor);
        let apps = receiver.try_recv().unwrap();
        assert_eq!(apps.len(), MAX_APPS);
        assert!(apps.contains_key("app:game0.exe"));
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn one_snapshot_per_change_for_hits_misses_replacements_and_removals() {
        let mut cache = Cache::default();
        let apps = Apps::from([
            ("app:game.exe".into(), r"C:\private\game.exe".into()),
            ("app:other.exe".into(), r"C:\private\other.exe".into()),
        ]);
        let update = cache.refresh(apps.clone(), |path| {
            path.ends_with("game.exe").then(|| "icon".into())
        });
        assert_eq!(update, Some(json!({"app:game.exe":"icon"})));
        assert!(
            cache
                .refresh(apps.clone(), |_| panic!("repeated lookup"))
                .is_none()
        );
        let mut changed = apps;
        changed.insert("app:game.exe".into(), r"C:\private\v2\game.exe".into());
        let update = cache.refresh(changed, |_| Some("new".into()));
        assert_eq!(update, Some(json!({"app:game.exe":"new"})));
        assert_eq!(
            cache.refresh(Apps::new(), |_| unreachable!()),
            Some(json!({}))
        );
    }
}
