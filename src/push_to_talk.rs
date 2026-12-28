// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Push to talk shares a key with the voice client. Unlike the master toggle,
//! it never registers an exclusive shortcut or intercepts input events.
use serde::{Deserialize, Serialize};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub key: u8,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Binding {
    pub fn validate(self) -> Result<(), &'static str> {
        // Windows virtual keys offered by the picker. Exclude primary clicks,
        // Escape, Windows keys and reserved or unassigned key codes.
        match self.key {
            4..=6
            | 8
            | 9
            | 13
            | 19
            | 20
            | 32..=40
            | 44..=46
            | 48..=57
            | 65..=90
            | 93
            | 96..=135
            | 144
            | 145
            | 186..=192
            | 219..=222
            | 226 => {}
            160..=165 if !self.ctrl && !self.shift && !self.alt => {}
            _ => return Err("Choose a supported push-to-talk key or mouse button."),
        }
        if self.key == b'D' && self.ctrl && self.shift && !self.alt {
            return Err("Ctrl+Shift+D is reserved for toggling ducking.");
        }
        Ok(())
    }

    pub fn held(self, down: impl Fn(u8) -> bool) -> bool {
        // Only check the chosen key and required modifiers. Holding Shift
        // to sprint, for example, shouldn't release an unrelated PTT key.
        down(self.key)
            && (!self.ctrl || down(VK_CONTROL.0 as u8))
            && (!self.shift || down(VK_SHIFT.0 as u8))
            && (!self.alt || down(VK_MENU.0 as u8))
    }
}

pub fn down(key: u8) -> bool {
    // SAFETY: The argument is a virtual key code. The high bit alone reports
    // the current state, even if the window was hidden during key release.
    unsafe { GetAsyncKeyState(i32::from(key)) < 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single(key: u8) -> Binding {
        Binding {
            key,
            ctrl: false,
            shift: false,
            alt: false,
        }
    }

    #[test]
    fn hold_tracks_releases_without_requiring_a_key_up_event() {
        let binding = Binding {
            ctrl: true,
            alt: true,
            ..single(b'V')
        };
        let held = |keys: &[u8]| binding.held(|k| keys.contains(&k));
        assert!(!held(b"V"));
        assert!(held(&[17, 18, b'V']));
        assert!(held(&[17, 18, b'V', 16]));
        assert!(!held(&[17, b'V']));
        assert!(!held(&[17, 18]));
        assert!(!held(&[]));
    }

    #[test]
    fn supports_mouse_buttons_and_side_specific_modifiers() {
        for code in [4, 5, 6, 160, 161, 162, 163, 164, 165] {
            let key = single(code);
            assert!(key.validate().is_ok());
            assert!(key.held(|k| k == code));
            assert!(!key.held(|k| k == code + 1));
        }
    }

    #[test]
    fn rejects_invalid_keys_and_the_global_toggle() {
        for code in [0, 1, 2, 27, 91, 255] {
            assert!(single(code).validate().is_err());
        }
        let toggle = Binding {
            ctrl: true,
            shift: true,
            ..single(b'D')
        };
        assert!(toggle.validate().is_err());
        assert!(single(b'D').validate().is_ok());
    }
}
