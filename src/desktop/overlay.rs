// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! A passive desktop indicator. Never attach to a game or retain a WebView.
//! All window and graphics objects stay on the desktop event loop thread.

use super::ICON;
use crate::config::IndicatorStyle;
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
        Graphics::Gdi::{
            AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER,
            BLENDFUNCTION, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW,
            DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX,
            DT_SINGLELINE, DT_VCENTER, DeleteDC, DrawTextW, GdiFlush, GetMonitorInfoW, HDC,
            HGDIOBJ, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
            MonitorFromWindow, OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetTextColor,
            TRANSPARENT,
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

// The heading is part of Layout so switching on or off invalidates the
// cached bitmap even when the position, source and colors are unchanged.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Heading {
    Activity,
    On,
    Off,
}

impl Heading {
    fn confirmation(enabled: bool) -> Self {
        if enabled { Self::On } else { Self::Off }
    }

    fn text(self) -> &'static str {
        match self {
            Self::Activity => "Ducking",
            Self::On => "Ducking on",
            Self::Off => "Ducking off",
        }
    }

    fn color(self) -> [u8; 3] {
        match self {
            Self::Activity => [244, 245, 247],
            Self::On => [107, 236, 182],
            Self::Off => [255, 199, 90],
        }
    }
}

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
        style: IndicatorStyle,
    ) -> Result<(), String> {
        if !enabled || !activity.0 {
            self.0 = None;
            return Ok(());
        }
        // Hidden fields must not cause a redraw on every change.
        let percent = if style.amount || style.bar {
            activity.2.min(100)
        } else {
            0
        };
        self.show(Heading::Activity, &activity.1, percent, accent, style)
    }

    pub(super) fn confirmation(
        &mut self,
        enabled: bool,
        source: &'static str,
        accent: [u8; 3],
        style: IndicatorStyle,
    ) -> Result<(), String> {
        self.show(Heading::confirmation(enabled), source, 0, accent, style)
    }

    fn show(
        &mut self,
        heading: Heading,
        source: &str,
        percent: u8,
        accent: [u8; 3],
        style: IndicatorStyle,
    ) -> Result<(), String> {
        let trigger = if style.source { source } else { "" };
        // Taking ownership also ensures a failed redraw removes stale text.
        self.0 = Popup::show(self.0.take(), trigger, percent, accent, style, heading);
        if self.0.is_none() {
            return Err("Could not show the ducking indicator. Check your display settings or turn the indicator off.".into());
        }
        Ok(())
    }
}

impl Popup {
    fn show(
        current: Option<Self>,
        trigger: &str,
        percent: u8,
        accent: [u8; 3],
        style: IndicatorStyle,
        heading: Heading,
    ) -> Option<Self> {
        // SAFETY: Only use the foreground window to choose a monitor, never
        // to activate, change, or inspect another app. rcWork excludes taskbars.
        let monitor = unsafe {
            if style.primary {
                // The primary monitor contains virtual desktop point (0, 0).
                MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY)
            } else {
                MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY)
            }
        };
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
        let layout = Layout::new(work, unsafe { GetDpiForWindow(popup.hwnd) }, style, heading)?;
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

// The Settings sample uses the exact desktop bitmap at 2x resolution.
// GDI uses premultiplied BGRA, while the PNG encoder takes straight RGBA.
pub(super) fn preview(
    style: IndicatorStyle,
    trigger: &str,
    percent: u8,
    accent: [u8; 3],
) -> Option<(u32, u32, Vec<u8>)> {
    sample(style, Heading::Activity, trigger, percent.min(100), accent)
}

pub(super) fn preview_confirmation(
    style: IndicatorStyle,
    enabled: bool,
    source: &'static str,
    accent: [u8; 3],
) -> Option<(u32, u32, Vec<u8>)> {
    sample(style, Heading::confirmation(enabled), source, 0, accent)
}

fn sample(
    style: IndicatorStyle,
    heading: Heading,
    trigger: &str,
    percent: u8,
    accent: [u8; 3],
) -> Option<(u32, u32, Vec<u8>)> {
    let work = RECT {
        right: 1920,
        bottom: 1080,
        ..Default::default()
    };
    let layout = Layout::new(work, 192, style, heading)?;
    layout.render(trigger, percent, accent, |_, pixels| {
        let mut rgba = Vec::with_capacity(pixels.len() * 4);
        for &[b, g, r, a] in pixels {
            let alpha = u32::from(a);
            let channel = |v: u8| ((u32::from(v) * 255 + alpha / 2) / alpha.max(1)).min(255) as u8;
            rgba.extend([
                channel(r),
                channel(g),
                channel(b),
                ((alpha * u32::from(alpha_byte(layout.style.opacity)) + 127) / 255) as u8,
            ]);
        }
        Some((layout.size.cx as u32, layout.size.cy as u32, rgba))
    })
}

// Combine DPI and the user's size percentage before rounding to pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Scale(i32);

impl Scale {
    const BASE: i32 = 96 * 100;

    fn px(self, logical: i32) -> i32 {
        (self.0 * logical + Self::BASE / 2) / Self::BASE
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    origin: POINT,
    size: SIZE,
    scale: Scale,
    style: IndicatorStyle,
    heading: Heading,
    padding: i32,
    middle: i32,
    text_x: i32,
    text_width: i32,
    meter_x: i32,
    meter_width: i32,
}

// Preserve size before the requested edge inset if space is tight.
fn position(start: i32, remaining: i32, inset: i32, percent: u8) -> i32 {
    let gap = inset.min(remaining / 2);
    let offset = (i64::from(remaining - gap * 2) * i64::from(percent) + 50) / 100;
    start + gap + offset as i32
}

impl Layout {
    fn new(work: RECT, dpi: u32, mut style: IndicatorStyle, heading: Heading) -> Option<Self> {
        // A control change is a status message, even with an icon-only or
        // meter-only layout. It has no associated reduction to display.
        if heading != Heading::Activity {
            style.title = true;
            style.amount = false;
            style.bar = false;
        }
        let style = style.normalized();
        // Pack only visible columns. The three are the icon, labels and meter.
        let text = style.title || style.source;
        let meter = style.amount || style.bar;
        let columns = i32::from(style.icon) + i32::from(text) + i32::from(meter);
        let padding = if columns == 1 { 8 } else { 12 };
        let text_x = padding + if style.icon { 36 + 8 } else { 0 };
        let text_width = match heading {
            Heading::Activity if style.source => 120,
            Heading::Activity => 62,
            Heading::On | Heading::Off => 112,
        };
        let meter_x = text_x + if text { text_width + 8 } else { 0 };
        let meter_width = if style.bar && !style.amount && columns == 1 {
            96
        } else {
            60
        };
        let width = padding
            + if meter {
                meter_x + meter_width
            } else if text {
                text_x + text_width
            } else {
                padding + 36
            };
        let height = if style.source && style.title {
            64
        } else if style.icon || (style.amount && style.bar) {
            52
        } else if text || style.amount {
            40
        } else {
            18
        };
        let dpi = dpi.min(768) as i32;
        let w = work.right.checked_sub(work.left)?;
        let h = work.bottom.checked_sub(work.top)?;
        let scale = Scale(
            (dpi * i32::from(style.scale))
                .min(w.saturating_mul(Scale::BASE) / width)
                .min(h.saturating_mul(Scale::BASE) / height),
        );
        if scale.0 < Scale::BASE / 2 {
            return None;
        }
        let size = SIZE {
            cx: scale.px(width),
            cy: scale.px(height),
        };
        let gap = (dpi * i32::from(style.inset) + 48) / 96;
        let origin = POINT {
            x: position(work.left, w - size.cx, gap, style.x),
            y: position(work.top, h - size.cy, gap, style.y),
        };
        Some(Self {
            origin,
            size,
            scale,
            style,
            heading,
            padding,
            middle: height / 2,
            text_x,
            text_width,
            meter_x,
            meter_width,
        })
    }

    fn paint(self, hwnd: HWND, trigger: &str, percent: u8, accent: [u8; 3]) -> Option<()> {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha_byte(self.style.opacity),
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        self.render(trigger, percent, accent, |dc, _| {
            // SAFETY: The source DC and selected bitmap are owned by render.
            unsafe {
                UpdateLayeredWindow(
                    hwnd,
                    None,
                    Some(&self.origin),
                    Some(&self.size),
                    Some(dc),
                    Some(&POINT::default()),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                )
                .ok()
            }
        })
    }

    fn render<T>(
        self,
        trigger: &str,
        percent: u8,
        accent: [u8; 3],
        finish: impl FnOnce(HDC, &[[u8; 4]]) -> Option<T>,
    ) -> Option<T> {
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
        // SAFETY: This memory DC and tightly packed DIB are used only here.
        // Select guards restore each old object before releasing its replacement.
        // Flush pending text drawing before reading the bitmap in Rust.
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
            // GDI doesn't preserve alpha. White on black gives the coverage of
            // each antialiased glyph independently of the panel's opacity.
            SetBkMode(dc.0, TRANSPARENT);
            SetTextColor(dc.0, COLORREF(0x00ffffff));
            self.labels(&dc, trigger, percent)?;
            GdiFlush().ok().ok()?;
            let pixels = std::slice::from_raw_parts_mut(data, len);
            self.compose(pixels, percent, accent);
            finish(dc.0, pixels)
        }
    }

    fn labels(self, dc: &MemoryDc, trigger: &str, percent: u8) -> Option<()> {
        let s = self.style;
        let m = self.middle;
        let bounds = |top, bottom| [self.text_x, top, self.text_x + self.text_width, bottom];
        if s.title {
            let rect = if s.source {
                bounds(m - 20, m)
            } else {
                bounds(m - 12, m + 12)
            };
            let font = if self.heading == Heading::Activity {
                15
            } else {
                16
            };
            dc.text(self.scale, self.heading.text(), rect, font, !s.source)?;
        }
        if s.source {
            let name = match trigger {
                "Default communications mic" => "Default comms mic",
                "" => "Ducking",
                name => name,
            };
            let rect = if s.title {
                bounds(m, m + 20)
            } else {
                bounds(m - 12, m + 12)
            };
            dc.text(self.scale, name, rect, 13, !s.title)?;
        }
        if s.amount {
            let y = m - if s.bar { 6 } else { 0 };
            dc.text(
                self.scale,
                &format!("−{percent}%"),
                [
                    self.meter_x,
                    y - 12,
                    self.meter_x + self.meter_width,
                    y + 12,
                ],
                18,
                true,
            )?;
        }
        Some(())
    }

    fn compose(self, pixels: &mut [[u8; 4]], percent: u8, accent: [u8; 3]) {
        let w = self.size.cx as usize;
        let h = self.size.cy as usize;
        let px = |v| self.scale.px(v) as usize;
        let radius = px(self.middle.min(12));
        let stroke = px(1);
        let alpha = alpha_byte(self.style.background);
        let fill = premultiplied([34, 30, 27], alpha);
        let meter = px(self.meter_x);
        let middle = px(self.middle);
        for (y, row) in pixels.chunks_exact_mut(w).enumerate() {
            let v = y.min(h - 1 - y);
            for (x, p) in row.iter_mut().enumerate() {
                let coverage = p[1];
                *p = fill;
                let u = x.min(w - 1 - x);
                if u.min(v) < radius {
                    let dx = (radius.saturating_sub(u) as f32 - 0.5).max(0.0);
                    let dy = (radius.saturating_sub(v) as f32 - 0.5).max(0.0);
                    let edge = radius as f32 + 0.5 - (dx * dx + dy * dy).sqrt();
                    if edge <= stroke as f32 {
                        *p = premultiplied(
                            [76, 68, 60],
                            (f32::from(alpha) * edge.clamp(0.0, 1.0)) as u8,
                        );
                    }
                }
                if coverage != 0 {
                    let color = if x >= meter {
                        accent
                    } else if self.style.title && y >= middle && self.style.source {
                        [178, 187, 201]
                    } else {
                        self.heading.color()
                    };
                    *p = over(*p, color, coverage);
                }
            }
        }
        if self.style.icon {
            self.icon(pixels);
        }
        if self.style.bar {
            let (top, bottom) = if self.style.amount {
                (self.middle + 10, self.middle + 14)
            } else {
                (self.middle - 3, self.middle + 3)
            };
            let end = px(self.meter_x + self.meter_width);
            let [r, g, b] = accent;
            for y in px(top)..px(bottom) {
                let bar = &mut pixels[y * w + meter..y * w + end];
                let amount = bar.len() * usize::from(percent) / 100;
                bar[..amount].fill([b, g, r, 255]);
                bar[amount..].fill([70, 63, 56, 255]);
            }
        }
    }

    fn icon(self, pixels: &mut [[u8; 4]]) {
        let px = |v| self.scale.px(v) as usize;
        let icon = px(36);
        let samples = |n| [(4 * n + 1) * 16 / icon, (4 * n + 3) * 16 / icon];
        for y in 0..icon {
            let start = (y + px(self.middle - 18)) * self.size.cx as usize + px(self.padding);
            for x in 0..icon {
                let dest = &mut pixels[start + x];
                // Composite each of four subpixels before averaging. The
                // resulting alpha remains correct even with no background.
                let mut sum = [0u16; 4];
                for sy in samples(y) {
                    for sx in samples(x) {
                        let i = (sy * 64 + sx) * 4;
                        let sample = over(*dest, [ICON[i], ICON[i + 1], ICON[i + 2]], ICON[i + 3]);
                        for (value, channel) in sum.iter_mut().zip(sample) {
                            *value += u16::from(channel);
                        }
                    }
                }
                *dest = sum.map(|v| ((v + 2) / 4) as u8);
            }
        }
    }
}

fn alpha_byte(percent: u8) -> u8 {
    ((u16::from(percent) * 255 + 50) / 100) as u8
}

fn premultiplied(bgr: [u8; 3], alpha: u8) -> [u8; 4] {
    let [b, g, r] = bgr.map(|v| ((u16::from(v) * u16::from(alpha) + 127) / 255) as u8);
    [b, g, r, alpha]
}

// Draw a straight-alpha RGB sample over a premultiplied BGRA pixel.
fn over(mut dest: [u8; 4], [r, g, b]: [u8; 3], alpha: u8) -> [u8; 4] {
    let a = u16::from(alpha);
    for (out, src) in dest.iter_mut().zip([b, g, r, 255]) {
        *out = ((u16::from(src) * a + u16::from(*out) * (255 - a) + 127) / 255) as u8;
    }
    dest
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
        scale: Scale,
        text: &str,
        bounds: [i32; 4],
        height: i32,
        centered: bool,
    ) -> Option<()> {
        let mut text: Vec<_> = text.encode_utf16().collect();
        if text.is_empty() {
            return Some(());
        }
        let [left, top, right_edge, bottom] = bounds.map(|v| scale.px(v));
        let mut rect = RECT {
            left,
            top,
            right: right_edge,
            bottom,
        };
        let mut flags = DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;
        if centered {
            flags |= DT_CENTER;
        }
        // SAFETY: String length is explicit. No DT_MODIFYSTRING. The selected
        // font lives through drawing and is then deselected by the guard.
        unsafe {
            let font = CreateFontW(
                -scale.px(height),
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
            (DrawTextW(self.0, &mut text, &mut rect, flags) != 0).then_some(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: RECT = RECT {
        left: -1920,
        top: -80,
        right: 0,
        bottom: 960,
    };

    fn fields(mask: u8) -> IndicatorStyle {
        IndicatorStyle {
            icon: mask & 1 != 0,
            title: mask & 2 != 0,
            source: mask & 4 != 0,
            amount: mask & 8 != 0,
            bar: mask & 16 != 0,
            scale: 100,
            opacity: 100,
            ..Default::default()
        }
    }

    #[test]
    fn respects_dpi_and_negative_coordinates_at_each_anchor() {
        let style = fields(31);
        let normal = Layout::new(WORK, 96, style, Heading::Activity).unwrap();
        assert_eq!(normal.origin, POINT { x: -272, y: 880 });
        let large = Layout::new(WORK, 144, style, Heading::Activity).unwrap();
        assert_eq!(large.size, SIZE { cx: 384, cy: 96 });
        assert_eq!(large.origin, POINT { x: -408, y: 840 });
        assert!(Layout::new(WORK, 0, style, Heading::Activity).is_none());
        let style = IndicatorStyle {
            scale: 50,
            inset: 30,
            x: 0,
            y: 0,
            ..style
        };
        let small = Layout::new(WORK, 192, style, Heading::Activity).unwrap();
        assert_eq!(small.size, normal.size);
        assert_eq!(small.origin, POINT { x: -1860, y: -20 });
        let centered = Layout::new(
            WORK,
            192,
            IndicatorStyle {
                x: 50,
                y: 50,
                ..style
            },
            Heading::Activity,
        )
        .unwrap();
        assert_eq!(centered.origin, POINT { x: -1088, y: 408 });
    }

    #[test]
    fn slots_shrink_to_the_visible_content() {
        for (mask, width, height) in [
            (31, 256, 64),
            (1, 52, 52),
            (8, 76, 40),
            (16, 112, 18),
            (4, 136, 40),
            (6, 136, 64),
        ] {
            let layout = Layout::new(WORK, 96, fields(mask), Heading::Activity).unwrap();
            assert_eq!(
                layout.size,
                SIZE {
                    cx: width,
                    cy: height
                }
            );
        }
    }

    #[test]
    fn confirmations_always_show_the_state_instead_of_a_meter() {
        assert_eq!(Heading::confirmation(true).text(), "Ducking on");
        assert_eq!(Heading::confirmation(false).text(), "Ducking off");
        for mask in 1..32 {
            let style = IndicatorStyle {
                scale: 50,
                x: 0,
                y: 0,
                primary: true,
                background: 0,
                opacity: 70,
                ..fields(mask)
            };
            let on = Layout::new(WORK, 192, style, Heading::On).unwrap();
            let off = Layout::new(WORK, 192, style, Heading::Off).unwrap();
            // The layout also serves as the native bitmap cache key.
            assert_ne!(on, off);
            assert_eq!(on.size, off.size);
            assert_eq!(on.size.cx, if style.icon { 180 } else { 128 });
            assert_eq!(on.origin, POINT { x: -1888, y: -48 });
            assert_eq!(
                on.style,
                IndicatorStyle {
                    title: true,
                    amount: false,
                    bar: false,
                    ..style
                }
            );
        }
    }

    #[test]
    fn confirmation_samples_distinguish_states_and_respect_hidden_sources() {
        let style = IndicatorStyle {
            background: 0,
            ..fields(8)
        };
        let sample = |style, enabled, source| {
            preview_confirmation(style, enabled, source, [0; 3])
                .unwrap()
                .2
        };
        let on = sample(style, true, "Hotkey");
        let off = sample(style, false, "Hotkey");
        assert_eq!(on, sample(style, true, "Output switch"));
        assert!(on.as_chunks::<4>().0.contains(&[107, 236, 182, 255]));
        assert!(off.as_chunks::<4>().0.contains(&[255, 199, 90, 255]));
        // The words themselves must differ for users who cannot see the tint.
        assert!(
            on.iter()
                .skip(3)
                .step_by(4)
                .ne(off.iter().skip(3).step_by(4))
        );
        let style = IndicatorStyle {
            source: true,
            ..style
        };
        let from_key = sample(style, true, "Hotkey");
        let from_device = sample(style, true, "Output switch");
        let middle = from_key.len() / 2;
        assert_eq!(from_key[..middle], from_device[..middle]);
        assert_ne!(from_key[middle..], from_device[middle..]);
    }

    #[test]
    fn all_field_combinations_fit_small_work_area_at_extreme_scales() {
        let tiny = RECT {
            left: -320,
            top: 10,
            right: 0,
            bottom: 160,
        };
        for mask in 1..32 {
            for (dpi, scale) in [(96, 50), (120, 75), (144, 85), (240, 160)] {
                let style = IndicatorStyle {
                    scale,
                    x: 27,
                    y: 83,
                    inset: 100,
                    ..fields(mask)
                };
                let layout = Layout::new(tiny, dpi, style, Heading::Activity).unwrap();
                assert!(layout.origin.x >= tiny.left && layout.origin.y >= tiny.top);
                assert!(
                    layout.origin.x + layout.size.cx <= tiny.right
                        && layout.origin.y + layout.size.cy <= tiny.bottom
                );
                let mut pixels = vec![[0; 4]; (layout.size.cx * layout.size.cy) as usize];
                layout.compose(&mut pixels, 100, [3, 30, 255]);
                assert!(pixels.iter().all(|p| p[..3].iter().all(|c| *c <= p[3])));
            }
        }
    }

    #[test]
    fn transparent_background_preserves_each_element_and_global_opacity() {
        for mask in [1, 2, 4, 8, 16] {
            let style = IndicatorStyle {
                opacity: 50,
                background: 0,
                ..fields(mask)
            };
            let (w, h, pixels) = preview(style, "Discord", 80, [11, 22, 33]).unwrap();
            assert_eq!(pixels.len(), (w * h * 4) as usize);
            assert_eq!(&pixels[..4], &[0; 4]);
            assert_eq!(
                pixels.as_chunks::<4>().0.iter().map(|p| p[3]).max(),
                Some(128)
            );
            if mask == 16 {
                let at = |x: u32| ((h / 2 * w + x) * 4) as usize;
                assert_eq!(&pixels[at(40)..][..4], &[11, 22, 33, 128]);
                assert_eq!(&pixels[at(200)..][..4], &[56, 63, 70, 128]);
            }
        }
    }

    #[test]
    fn png_preview_keeps_text_and_edges_over_a_transparent_background() {
        use base64::prelude::*;

        let style = IndicatorStyle {
            background: 0,
            ..fields(6)
        };
        let (width, height, pixels) = preview(style, "Discord", 80, [0; 3]).unwrap();
        let image = crate::app_icons::png_url(width, height, &pixels).unwrap();
        let data = BASE64_STANDARD
            .decode(image.strip_prefix("data:image/png;base64,").unwrap())
            .unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(data))
            .read_info()
            .unwrap();
        let mut decoded = vec![0; pixels.len()];
        let frame = reader.next_frame(&mut decoded).unwrap();
        assert_eq!((frame.width, frame.height), (272, 128));
        assert_eq!(frame.color_type, png::ColorType::Rgba);
        assert_eq!(decoded, pixels);
        let (title, source) = decoded.split_at(decoded.len() / 2);
        for (line, color) in [(title, [244, 245, 247]), (source, [178, 187, 201])] {
            let (pixels, _) = line.as_chunks::<4>();
            assert!(pixels.iter().any(|p| p[..3] == color && p[3] == 255));
            assert!(pixels.iter().any(|p| p[3] == 0));
            // Straight-alpha PNG edges should retain the glyph's brightness.
            assert!(
                pixels
                    .iter()
                    .filter(|p| p[3] >= 64 && p[3] < 255)
                    .all(|p| p[0].abs_diff(color[0]) <= 2)
            );
        }
    }

    #[test]
    fn hidden_fields_leave_no_text_or_meter_behind() {
        let style = fields(1);
        let a = preview(style, "Discord", 80, [255, 0, 0]).unwrap();
        let b = preview(style, "Other", 20, [0, 255, 0]).unwrap();
        assert_eq!(a, b);
        assert_eq!(
            a.2[((a.0 * 8 + a.0 / 2) * 4 + 3) as usize],
            alpha_byte(style.background)
        );
    }

    #[test]
    fn off_and_idle_do_not_create_a_window() {
        let mut overlay = Overlay::default();
        overlay
            .update(false, &(true, "Discord".into(), 80), [0; 3], fields(31))
            .unwrap();
        overlay
            .update(true, &Default::default(), [0; 3], fields(31))
            .unwrap();
        assert!(overlay.0.is_none());
    }
}
