// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Translate the Windows key saved by the WebView picker into a native
//! global shortcut. A registration lives only as long as its owning window.
use crate::push_to_talk::Binding;
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};

pub const fn default_key() -> Binding {
    Binding {
        key: b'D',
        ctrl: true,
        shift: true,
        alt: false,
    }
}

pub fn hotkey(binding: Binding) -> Result<HotKey, &'static str> {
    use Code::*;
    // A global shortcut reserves the key even while another app has focus.
    // Keep ordinary typing and navigation keys available without modifiers.
    if !binding.ctrl && !binding.alt && !matches!(binding.key, 19 | 112..=135 | 145) {
        return Err("Use Ctrl or Alt with this key, or choose a function key.");
    }
    let key = match binding.key {
        8 => Backspace,
        9 => Tab,
        13 => Enter,
        19 => Pause,
        20 => CapsLock,
        32 => Space,
        33 => PageUp,
        34 => PageDown,
        35 => End,
        36 => Home,
        37 => ArrowLeft,
        38 => ArrowUp,
        39 => ArrowRight,
        40 => ArrowDown,
        44 => PrintScreen,
        45 => Insert,
        46 => Delete,
        n @ b'0'..=b'9' => [
            Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
        ][usize::from(n - b'0')],
        n @ b'A'..=b'Z' => [
            KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN,
            KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
        ][usize::from(n - b'A')],
        93 => ContextMenu,
        n @ 96..=105 => [
            Numpad0, Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8,
            Numpad9,
        ][usize::from(n - 96)],
        106 => NumpadMultiply,
        107 => NumpadAdd,
        108 => NumpadComma,
        109 => NumpadSubtract,
        110 => NumpadDecimal,
        111 => NumpadDivide,
        123 => return Err("Choose a different function key. F12 is reserved by Windows."),
        n @ 112..=135 => [
            F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12, F13, F14, F15, F16, F17, F18, F19,
            F20, F21, F22, F23, F24,
        ][usize::from(n - 112)],
        144 => NumLock,
        145 => ScrollLock,
        186 => Semicolon,
        187 => Equal,
        188 => Comma,
        189 => Minus,
        190 => Period,
        191 => Slash,
        192 => Backquote,
        219 => BracketLeft,
        220 => Backslash,
        221 => BracketRight,
        222 => Quote,
        226 => IntlBackslash,
        _ => return Err("Choose a keyboard shortcut for toggling ducking."),
    };
    let mut mods = Modifiers::empty();
    mods.set(Modifiers::CONTROL, binding.ctrl);
    mods.set(Modifiers::SHIFT, binding.shift);
    mods.set(Modifiers::ALT, binding.alt);
    Ok(HotKey::new(Some(mods), key))
}

pub struct Registered {
    id: u32,
    _owner: GlobalHotKeyManager,
}

impl Registered {
    pub fn new(binding: Binding) -> Result<Self, String> {
        let key = hotkey(binding)?;
        let owner = GlobalHotKeyManager::new()
            .map_err(|e| format!("Could not set up the ducking shortcut. {e}"))?;
        owner.register(key).map_err(|_| "Windows couldn’t register this shortcut. It may be in use. Choose another in Settings.")?;
        Ok(Self {
            id: key.id(),
            _owner: owner,
        })
    }

    pub fn matches(&self, event: &GlobalHotKeyEvent) -> bool {
        // A released or replaced binding can still have queued messages.
        event.id == self.id && event.state == HotKeyState::Pressed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_preserves_the_original_shortcut_without_repeating() {
        let key = hotkey(default_key()).unwrap();
        assert_eq!(
            key,
            HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyD)
        );
        assert!(!key.repeat);
    }

    #[test]
    fn supports_single_function_keys_and_modified_keyboard_keys() {
        let mut k = Binding {
            key: 120,
            ctrl: false,
            shift: false,
            alt: false,
        };
        assert_eq!(hotkey(k).unwrap().key, Code::F9);
        for key in [19, 112, 135, 145] {
            k.key = key;
            assert!(hotkey(k).is_ok());
        }
        for key in [0, 4, 27, 32, b'A', b'0', 123, 160] {
            k.key = key;
            assert!(hotkey(k).is_err());
        }
        k.alt = true;
        for (vk, code) in [
            (b'A', Code::KeyA),
            (b'Z', Code::KeyZ),
            (b'9', Code::Digit9),
            (100, Code::Numpad4),
            (33, Code::PageUp),
            (188, Code::Comma),
        ] {
            k.key = vk;
            assert_eq!(hotkey(k).unwrap(), HotKey::new(Some(Modifiers::ALT), code));
        }
        for key in [0, 4, 6, 27, 123, 160, 255] {
            k.key = key;
            assert!(hotkey(k).is_err());
        }
    }
}
