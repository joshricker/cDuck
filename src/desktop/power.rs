// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Windows sends suspend and shutdown directly to the window procedure.
//! The ordinary event-loop tick may not run before sleep or process exit.
use crate::worker::Power;
use std::cell::RefCell;
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMECRITICAL, PBT_APMSUSPEND, WM_ENDSESSION,
            WM_POWERBROADCAST, WM_QUERYENDSESSION,
        },
    },
};

thread_local! {
    // The desktop owns one top-level window. Keep a channel, never a
    // pointer into Desktop, which can be mutably borrowed during dispatch.
    static AUDIO: RefCell<Option<Power>> = const { RefCell::new(None) };
}

pub(super) struct Notifications(HWND);

impl Notifications {
    pub(super) fn install(hwnd: HWND, power: Power) -> Option<Self> {
        // SAFETY: The window belongs to the calling UI thread. No borrowed
        // data is passed to the callback. Registration ends with the window.
        unsafe { SetWindowSubclass(hwnd, Some(handle), 1, 0) }
            .ok()
            .ok()?;
        AUDIO.replace(Some(power));
        Some(Self(hwnd))
    }
}

impl Drop for Notifications {
    fn drop(&mut self) {
        AUDIO.replace(None);
        // SAFETY: Same owning UI thread, procedure and subclass ID. If the
        // window already closed, Windows has removed the subclass itself.
        unsafe {
            let _ = RemoveWindowSubclass(self.0, Some(handle), 1);
        }
    }
}

#[derive(Debug, PartialEq)]
enum Action {
    Suspend,
    Resume,
}

fn action(message: u32, parameter: usize) -> Option<Action> {
    match (message, parameter as u32) {
        (WM_POWERBROADCAST, PBT_APMSUSPEND) | (WM_QUERYENDSESSION, _) => Some(Action::Suspend),
        // Automatic resume is sent before the user-present notification.
        // Reopen devices just once. A cancelled shutdown must also resume.
        (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMECRITICAL)
        | (WM_ENDSESSION, 0) => Some(Action::Resume),
        _ => None,
    }
}

unsafe extern "system" fn handle(
    hwnd: HWND,
    message: u32,
    param: WPARAM,
    data: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if let Some(event) = action(message, param.0) {
        let _ = AUDIO.try_with(|slot| {
            if let Ok(power) = slot.try_borrow()
                && let Some(audio) = power.as_ref()
            {
                match event {
                    Action::Suspend => audio.suspend(),
                    Action::Resume => audio.resume(),
                }
            }
        });
    }
    // SAFETY: Forward all parameters to the next procedure unchanged. We
    // never veto a shutdown, or ask Windows to delay a power transition.
    unsafe { DefSubclassProc(hwnd, message, param, data) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handle_sleep_wake_and_cancelled_shutdown() {
        assert_eq!(
            action(WM_POWERBROADCAST, PBT_APMSUSPEND as _),
            Some(Action::Suspend)
        );
        assert_eq!(
            action(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC as _),
            Some(Action::Resume)
        );
        assert_eq!(action(WM_POWERBROADCAST, 7), None);
        assert_eq!(action(WM_QUERYENDSESSION, 0), Some(Action::Suspend));
        assert_eq!(action(WM_ENDSESSION, 0), Some(Action::Resume));
        assert_eq!(action(WM_ENDSESSION, 1), None);
        assert_eq!(action(0, PBT_APMSUSPEND as _), None);
    }
}
