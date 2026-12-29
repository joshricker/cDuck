// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Keep window controls within the monitor work area at high Windows scaling.
use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    platform::windows::WindowExtWindows,
    window::Window,
};
use windows::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
};

pub(super) const MIN_SIZE: LogicalSize<f64> = LogicalSize::new(640., 480.);

fn fit_axis(start: i32, end: i32, pos: i32, outer: u32, inner: u32) -> (i32, u32) {
    let available = end.saturating_sub(start).max(1) as u32;
    let frame = outer.saturating_sub(inner);
    let size = inner.min(available.saturating_sub(frame)).max(1);
    let last = end.saturating_sub((size + frame) as i32).max(start);
    (pos.clamp(start, last), size)
}

pub(super) fn fit(window: &Window) {
    if window.is_maximized() || window.is_minimized() {
        return;
    }
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: The window owns the handle, and info is writable for this call.
    unsafe {
        let monitor = MonitorFromWindow(HWND(window.hwnd() as _), MONITOR_DEFAULTTONEAREST);
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return;
        }
    }
    let Ok(pos) = window.outer_position() else {
        return;
    };
    let work = info.rcWork;
    let outer = window.outer_size();
    let inner = window.inner_size();
    let (x, width) = fit_axis(work.left, work.right, pos.x, outer.width, inner.width);
    let (y, height) = fit_axis(work.top, work.bottom, pos.y, outer.height, inner.height);
    let size = PhysicalSize::new(width, height);
    if size != inner {
        window.set_inner_size(size);
    }
    let position = PhysicalPosition::new(x, y);
    if position != pos {
        window.set_outer_position(position);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_reserves_the_taskbar_and_scaled_title_bar() {
        assert_eq!(fit_axis(0, 1000, 62, 1190, 1120), (0, 930));
        assert_eq!(fit_axis(54, 768, 20, 786, 746), (54, 674));
    }

    #[test]
    fn expand_on_a_left_hand_monitor_keeps_the_window_reachable() {
        assert_eq!(fit_axis(-1920, 0, -390, 1100, 1080), (-1100, 1080));
        assert_eq!(fit_axis(-1920, 0, -1720, 980, 960), (-1720, 960));
    }
}
