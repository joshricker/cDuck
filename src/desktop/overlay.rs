// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! A passive desktop indicator. Never attach to a game or retain a WebView.
//! All window and graphics objects stay on the desktop event loop thread.

use super::ICON;
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
        Graphics::Gdi::{
            AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER,
            BLENDFUNCTION, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW,
            DEFAULT_CHARSET, DIB_RGB_COLORS, DT_END_ELLIPSIS, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE,
            DT_VCENTER, DeleteDC, DrawTextW, GdiFlush, GetMonitorInfoW, HDC, HGDIOBJ, HMONITOR,
            MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow, OUT_DEFAULT_PRECIS,
            SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
        },
        UI::{
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, GetForegroundWindow, HWND_TOPMOST, SWP_NOACTIVATE,
                SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos, ULW_ALPHA,
                UpdateLayeredWindow, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
            },
        },
    },
    core::{Owned, w},
};

#[derive(Default)]
pub(super) struct Overlay(Option<Popup>);

struct Popup {
    hwnd: HWND,
    monitor: HMONITOR,
    last: Option<(Layout, String, u8, [u8; 3])>,
}

impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: This thread created this window and is its sole owner.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

impl Overlay {
    pub(super) fn update(
        &mut self,
        enabled: bool,
        activity: &(bool, String, u8),
        accent: [u8; 3],
    ) -> Result<(), String> {
        // Taking ownership also ensures a failed redraw removes stale text.
        let current = self.0.take();
        if !enabled || !activity.0 {
            return Ok(());
        }
        let trigger = match activity.1.as_str() {
            "Default communications mic" => "Default comms mic",
            name => name,
        };
        self.0 = Popup::show(current, trigger, activity.2.min(100), accent);
        if self.0.is_none() {
            return Err("Could not show the ducking indicator. Check your display settings or turn the indicator off.".into());
        }
        Ok(())
    }
}

impl Popup {
    fn show(current: Option<Self>, trigger: &str, percent: u8, accent: [u8; 3]) -> Option<Self> {
        // SAFETY: Only use the foreground window to choose a monitor, never
        // to activate, change, or inspect another app. rcWork excludes taskbars.
        let monitor = unsafe { MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY) };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        unsafe { GetMonitorInfoW(monitor, &mut info).ok().ok()? };
        let work = info.rcWork;
        let mut popup = match current {
            Some(existing) if existing.monitor == monitor => existing,
            _ => {
                // SAFETY: Hidden, ownerless popup on the target monitor.
                // LAYERED + TRANSPARENT passes input through to the app below.
                // TOOLWINDOW excludes it from the taskbar and Alt+Tab.
                let hwnd = unsafe {
                    CreateWindowExW(
                        WS_EX_LAYERED
                            | WS_EX_TRANSPARENT
                            | WS_EX_NOACTIVATE
                            | WS_EX_TOOLWINDOW
                            | WS_EX_TOPMOST,
                        w!("STATIC"),
                        None,
                        WS_POPUP,
                        work.left,
                        work.top,
                        1,
                        1,
                        None,
                        None,
                        None,
                        None,
                    )
                    .ok()?
                };
                Self {
                    hwnd,
                    monitor,
                    last: None,
                }
            }
        };
        // Read our own DPI, even if the foreground game is not DPI-aware.
        let layout = Layout::new(work, unsafe { GetDpiForWindow(popup.hwnd) })?;
        if !popup
            .last
            .as_ref()
            .is_some_and(|(area, name, level, tint)| {
                *area == layout && name == trigger && *level == percent && *tint == accent
            })
        {
            layout.paint(popup.hwnd, trigger, percent, accent)?;
            if popup.last.is_none() {
                // SAFETY: UpdateLayeredWindow has already positioned the window.
                // Show without taking focus, including during a hotkey press.
                unsafe {
                    SetWindowPos(
                        popup.hwnd,
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                    )
                    .ok()?;
                }
            }
            popup.last = Some((layout, trigger.to_owned(), percent, accent));
        }
        Some(popup)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    origin: POINT,
    size: SIZE,
    dpi: i32,
}

fn px(dpi: i32, logical: i32) -> i32 {
    (dpi * logical + 48) / 96
}

impl Layout {
    fn new(work: RECT, dpi: u32) -> Option<Self> {
        const WIDTH: i32 = 256;
        const HEIGHT: i32 = 64;
        const GAP: i32 = 16;
        let dpi = (dpi.min(768) as i32)
            .min((work.right - work.left) * 96 / (WIDTH + 2 * GAP))
            .min((work.bottom - work.top) * 96 / (HEIGHT + 2 * GAP));
        if dpi < 48 {
            return None;
        }
        let size = SIZE {
            cx: px(dpi, WIDTH),
            cy: px(dpi, HEIGHT),
        };
        let origin = POINT {
            x: work.right - size.cx - px(dpi, GAP),
            y: work.bottom - size.cy - px(dpi, GAP),
        };
        Some(Self { origin, size, dpi })
    }

    fn paint(self, hwnd: HWND, trigger: &str, percent: u8, accent: [u8; 3]) -> Option<()> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: self.size.cx,
                biHeight: -self.size.cy, // Top-down 32-bit BGRA.
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let len = (self.size.cx * self.size.cy) as usize;
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 250,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: This memory DC and tightly packed DIB are used only here.
        // Select guards restore each old object before releasing its replacement.
        // No slice of the DIB survives a GDI call. Flush before accessing it again.
        unsafe {
            let dc = MemoryDc(CreateCompatibleDC(None));
            if dc.0.is_invalid() {
                return None;
            }
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let _bitmap = dc.select(bitmap.into())?;
            if bits.is_null() {
                return None;
            }
            let data = bits.cast::<[u8; 4]>();
            data.write_bytes(0, len);
            let pixels = std::slice::from_raw_parts_mut(data, len);
            pixels.fill([34, 30, 27, 255]);
            self.art(pixels, percent, accent);
            SetBkMode(dc.0, TRANSPARENT);
            dc.text(
                self.dpi,
                "Ducking",
                [244, 245, 247],
                [58, 11, 178, 32],
                15,
                false,
            )?;
            dc.text(
                self.dpi,
                trigger,
                [178, 187, 201],
                [58, 32, 178, 52],
                13,
                false,
            )?;
            dc.text(
                self.dpi,
                &format!("−{percent}%"),
                accent,
                [180, 12, 241, 40],
                18,
                true,
            )?;
            GdiFlush().ok().ok()?;
            self.mask(std::slice::from_raw_parts_mut(data, len));
            UpdateLayeredWindow(
                hwnd,
                None,
                Some(&self.origin),
                Some(&self.size),
                Some(dc.0),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
            .ok()
        }
    }

    fn art(self, pixels: &mut [[u8; 4]], percent: u8, [r, g, b]: [u8; 3]) {
        let scale = |n| px(self.dpi, n) as usize;
        let width = self.size.cx as usize;
        let icon = scale(36);
        // Average four subpixels from the same straight-alpha duck as the
        // tray. Blending each sample first keeps the transparent edges clean.
        let samples = |n| [(4 * n + 1) * 16 / icon, (4 * n + 3) * 16 / icon];
        for y in 0..icon {
            for x in 0..icon {
                let dest = &mut pixels[(y + scale(14)) * width + x + scale(12)];
                let mut rgb = [0u32; 3];
                for sy in samples(y) {
                    for sx in samples(x) {
                        let source = (sy * 64 + sx) * 4;
                        let alpha = u32::from(ICON[source + 3]);
                        for c in 0..3 {
                            rgb[c] += u32::from(ICON[source + 2 - c]) * alpha
                                + u32::from(dest[c]) * (255 - alpha);
                        }
                    }
                }
                dest[..3].copy_from_slice(&rgb.map(|v| ((v + 510) / 1020) as u8));
            }
        }
        let length = scale(52);
        for y in scale(44)..scale(47) {
            let start = y * width + scale(189);
            let bar = &mut pixels[start..start + length];
            bar.fill([70, 63, 56, 255]);
            bar[..length * usize::from(percent) / 100].fill([b, g, r, 255]);
        }
    }

    fn mask(self, pixels: &mut [[u8; 4]]) {
        // GDI text can clear the alpha byte. Restore the interior and
        // premultiply the anti-aliased outside edge for UpdateLayeredWindow.
        let radius = px(self.dpi, 12) as usize;
        let stroke = px(self.dpi, 1) as usize;
        let w = self.size.cx as usize;
        let h = self.size.cy as usize;
        for (y, row) in pixels.chunks_exact_mut(w).enumerate() {
            let v = y.min(h - 1 - y);
            for (x, p) in row.iter_mut().enumerate() {
                p[3] = 255;
                let u = x.min(w - 1 - x);
                if u.min(v) >= radius {
                    continue;
                }
                let dx = (radius.saturating_sub(u) as f32 - 0.5).max(0.0);
                let dy = (radius.saturating_sub(v) as f32 - 0.5).max(0.0);
                let edge = radius as f32 + 0.5 - (dx * dx + dy * dy).sqrt();
                if edge <= stroke as f32 {
                    let a = edge.clamp(0.0, 1.0);
                    *p = [76., 68., 60., 255.].map(|value| (value * a) as u8);
                }
            }
        }
    }
}

struct MemoryDc(HDC);

impl Drop for MemoryDc {
    fn drop(&mut self) {
        // SAFETY: Only private CreateCompatibleDC handles are stored here.
        unsafe {
            let _ = DeleteDC(self.0);
        }
    }
}

struct Selection<'a> {
    dc: &'a MemoryDc,
    old: HGDIOBJ,
    _owned: Owned<HGDIOBJ>,
}

impl Drop for Selection<'_> {
    fn drop(&mut self) {
        // SAFETY: The original selection belongs to this still-live DC.
        unsafe {
            SelectObject(self.dc.0, self.old);
        }
    }
}

impl MemoryDc {
    fn select(&self, object: HGDIOBJ) -> Option<Selection<'_>> {
        if object.is_invalid() {
            return None;
        }
        // SAFETY: Only newly created bitmaps or fonts are passed here.
        let owned = unsafe { Owned::new(object) };
        let old = unsafe { SelectObject(self.0, object) };
        if old.is_invalid() {
            return None;
        }
        Some(Selection {
            dc: self,
            old,
            _owned: owned,
        })
    }

    fn text(
        &self,
        dpi: i32,
        text: &str,
        [r, g, b]: [u8; 3],
        bounds: [i32; 4],
        height: i32,
        right: bool,
    ) -> Option<()> {
        let mut text: Vec<_> = text.encode_utf16().collect();
        if text.is_empty() {
            return Some(());
        }
        let [left, top, right_edge, bottom] = bounds.map(|v| px(dpi, v));
        let mut rect = RECT {
            left,
            top,
            right: right_edge,
            bottom,
        };
        let mut flags = DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;
        if right {
            flags |= DT_RIGHT;
        }
        // SAFETY: String length is explicit. No DT_MODIFYSTRING. The selected
        // font lives through drawing and is then deselected by the guard.
        unsafe {
            let font = CreateFontW(
                -px(dpi, height),
                0,
                0,
                0,
                if height == 13 { 400 } else { 600 },
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                w!("Segoe UI"),
            );
            let _font = self.select(font.into())?;
            SetTextColor(self.0, COLORREF(u32::from_le_bytes([r, g, b, 0])));
            (DrawTextW(self.0, &mut text, &mut rect, flags) != 0).then_some(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_dpi_work_area_and_negative_monitor_coordinates() {
        let work = RECT {
            left: -1920,
            top: -80,
            right: 0,
            bottom: 960,
        };
        let normal = Layout::new(work, 96).unwrap();
        let large = Layout::new(work, 144).unwrap();
        assert_eq!(normal.origin, POINT { x: -272, y: 880 });
        assert_eq!(large.size, SIZE { cx: 384, cy: 96 });
        assert_eq!(large.origin, POINT { x: -408, y: 840 });
        assert!(Layout::new(work, 0).is_none());
        let small = RECT {
            right: 320,
            bottom: 180,
            ..Default::default()
        };
        let tiny = Layout::new(small, 240).unwrap();
        assert!(tiny.origin.x >= 0 && tiny.origin.y >= 0);
    }

    #[test]
    fn transparent_corners_opaque_text_and_accent_in_bgra_order() {
        let work = RECT {
            right: 1920,
            bottom: 1080,
            ..Default::default()
        };
        let layout = Layout::new(work, 96).unwrap();
        let mut pixels = vec![[0; 4]; 256 * 64];
        layout.art(&mut pixels, 50, [1, 2, 3]);
        layout.mask(&mut pixels);
        assert_eq!(pixels[0], [0; 4]);
        assert_eq!(pixels[32 * 256 + 60][3], 255);
        assert_eq!(pixels[45 * 256 + 195], [3, 2, 1, 255]);
        assert_eq!(pixels[45 * 256 + 226], [70, 63, 56, 255]);
    }

    #[test]
    fn off_and_idle_do_not_create_a_window() {
        let mut overlay = Overlay::default();
        overlay
            .update(false, &(true, "Discord".into(), 80), [0; 3])
            .unwrap();
        overlay.update(true, &Default::default(), [0; 3]).unwrap();
        assert!(overlay.0.is_none());
    }
}
