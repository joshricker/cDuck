// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! A plain duck listens, a green down arrow signals attenuation, and a
//! grey duck with pause bars means the controller is switched off.
use super::ICON;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Indicator {
    Paused,
    Listening,
    Ducking,
}

impl Indicator {
    pub fn state(enabled: bool, ducking: bool) -> Self {
        if ducking {
            Self::Ducking
        } else if enabled {
            Self::Listening
        } else {
            Self::Paused
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Paused => "Paused",
            Self::Listening => "Listening",
            Self::Ducking => "Ducking",
        }
    }

    pub fn pixels(self) -> Vec<u8> {
        let mut pixels = ICON.to_vec();
        if self == Self::Listening {
            return pixels;
        }
        for (i, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if self == Self::Paused {
                let grey =
                    (u16::from(pixel[0]) + 2 * u16::from(pixel[1]) + u16::from(pixel[2])) / 4;
                pixel[..3].fill(grey as u8);
            }
            let x = (i % 64) as i32 - 46;
            let y = (i / 64) as i32 - 46;
            let radius = x * x + y * y;
            if radius > 18 * 18 {
                continue;
            }
            let mark = if self == Self::Ducking {
                ((-10..=3).contains(&y) && x.abs() <= 3)
                    || ((-1..=10).contains(&y) && x.abs() <= 10 - y)
            } else {
                y.abs() <= 8 && (3..=8).contains(&x.abs())
            };
            let color = if mark || radius > 15 * 15 {
                [18, 20, 23, 255]
            } else if self == Self::Ducking {
                [97, 229, 183, 255]
            } else {
                [230, 232, 238, 255]
            };
            pixel.copy_from_slice(&color);
        }
        pixels
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_distinguishes_pause_listening_and_preview_while_paused() {
        assert_eq!(Indicator::state(false, false), Indicator::Paused);
        assert_eq!(Indicator::state(true, false).pixels(), ICON.as_slice());
        for enabled in [false, true] {
            assert_eq!(Indicator::state(enabled, true), Indicator::Ducking);
        }
        assert_ne!(Indicator::Paused.pixels(), Indicator::Ducking.pixels());
        assert_ne!(Indicator::Ducking.pixels(), ICON.as_slice());
    }
}
