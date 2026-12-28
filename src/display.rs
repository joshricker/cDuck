// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Shared meter layout for live terminal output and plain-text snapshots.

use crate::audio::Monitor;
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute, queue,
    style::{Color, Print, ResetColor, SetForegroundColor},
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use std::io::{self, Write};
use std::time::Duration;
use unicode_width::UnicodeWidthChar;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const BAR_WIDTH: usize = 18;

// Decibels make quiet speech easier to see. The bar covers -60 to 0 dBFS.
fn meter_line(name: &str, peak: Option<f32>, columns: usize) -> (Color, String) {
    let (color, filled, level) = match peak {
        None => (Color::Yellow, 0, "n/a".to_string()),
        Some(0.0) => (Color::Reset, 0, "silent".to_string()),
        Some(value) => {
            let db = 20.0 * value.log10();
            let fraction = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
            let filled = (fraction * BAR_WIDTH as f32).round() as usize;
            (Color::Green, filled, format!("{db:.1}"))
        }
    };
    if columns < 48 {
        return (color, format!("{level:>6}  {name}"));
    }
    let bar = format!("{}{}", "█".repeat(filled), "·".repeat(BAR_WIDTH - filled));
    (color, format!("  {bar}  {level:>6}   {name}"))
}

fn rows(monitor: &Monitor, columns: usize) -> Vec<(Color, String)> {
    let mut lines = vec![
        (Color::Yellow, monitor.trigger_status.clone()),
        (Color::Cyan, "PLAYBACK".into()),
    ];
    if monitor.playback.is_empty() && monitor.warnings.is_empty() {
        lines.push((Color::Reset, "  No playback devices found.".into()));
    }
    for output in &monitor.playback {
        lines.push((Color::Reset, format!("  {}", output.name)));
        let sessions = match &output.sessions {
            Ok(sessions) => sessions,
            Err(error) => {
                lines.push((Color::Yellow, format!("    Sessions unavailable: {error}")));
                continue;
            }
        };
        if sessions.is_empty() {
            lines.push((Color::Reset, "    No app sessions yet.".into()));
        }
        for session in sessions {
            let mut label = session.label();
            if columns == usize::MAX {
                label.push_str(&format!("  {}", session.id));
            }
            lines.push(meter_line(&label, session.peak, columns));
        }
    }
    lines.push((Color::Reset, String::new()));
    lines.push((Color::Cyan, "MICROPHONES AND OTHER INPUTS".into()));
    if monitor.inputs.is_empty() && monitor.warnings.is_empty() {
        lines.push((
            Color::Reset,
            "  No inputs found in this Windows session.".into(),
        ));
    }
    for input in &monitor.inputs {
        let mut label = input.label();
        if columns == usize::MAX {
            label.push_str(&format!("  {}", input.id));
        }
        lines.push(meter_line(&label, input.peak, columns));
    }
    for warning in &monitor.warnings {
        lines.push((Color::Yellow, format!("  {warning}")));
    }
    lines
}

// Device and app names can contain arbitrary Unicode. Never let a label wrap
// into another row or send terminal commands.
fn fit(text: &str, columns: usize) -> String {
    let mut remaining = columns;
    text.chars()
        .filter(|c| !c.is_control())
        .take_while(|c| {
            let width = c.width().unwrap_or(0);
            if width > remaining {
                return false;
            }
            remaining -= width;
            true
        })
        .collect()
}

pub fn print_snapshot(monitor: &Monitor) -> io::Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "cDuck {VERSION} | Peak levels (dBFS) | Read-only")?;
    for (_, line) in rows(monitor, usize::MAX) {
        writeln!(out, "{}", fit(&line, usize::MAX))?;
    }
    writeln!(out)
}

pub struct Screen {
    offset: usize,
    duck: bool,
}

impl Screen {
    pub fn open(duck: bool) -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let screen = Self { offset: 0, duck };
        execute!(io::stdout(), EnterAlternateScreen, Hide)?;
        Ok(screen)
    }

    pub fn draw(&mut self, monitor: &Monitor, enabled: bool) -> io::Result<bool> {
        let (width, height) = terminal::size()?;
        let columns = width.saturating_sub(1) as usize;
        let visible = height.saturating_sub(2) as usize;
        let lines = rows(monitor, columns);
        let last = lines.len().saturating_sub(visible);
        while event::poll(Duration::ZERO)? {
            if let Event::Key(key) = event::read()?
                && key.kind != KeyEventKind::Release
            {
                match key.code {
                    KeyCode::Esc | KeyCode::Char('q' | 'Q') => return Ok(false),
                    KeyCode::Char('c' | 'C') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        return Ok(false);
                    }
                    KeyCode::Up => self.offset = self.offset.saturating_sub(1),
                    KeyCode::Down => self.offset = (self.offset + 1).min(last),
                    _ => {}
                }
            }
        }
        self.offset = self.offset.min(last);
        let mut out = io::stdout().lock();
        let title = if self.duck {
            let status = if enabled { "ENABLED" } else { "PAUSED" };
            format!("cDuck {VERSION}   DUCKING {status}   Peak levels (dBFS)")
        } else if columns < 48 {
            "cDuck  |  LIVE  |  dBFS".to_string()
        } else {
            format!("cDuck {VERSION}   LIVE   Peak levels (dBFS)   Read-only")
        };
        let help = if last > 0 {
            "Q quit   Up/Down scroll"
        } else {
            "Q quit   |   n/a = meter unavailable"
        };
        let header = [(Color::Yellow, title), (Color::Reset, help.to_string())];
        let frame = header
            .iter()
            .chain(lines.iter().skip(self.offset).take(visible));
        for (y, (color, line)) in frame.take(height as usize).enumerate() {
            queue!(
                out,
                MoveTo(0, y as u16),
                SetForegroundColor(*color),
                Print(fit(line, columns)),
                ResetColor,
                Clear(ClearType::UntilNewLine)
            )?;
        }
        // Remove leftover lines when an app or device disappears.
        queue!(out, Clear(ClearType::FromCursorDown))?;
        out.flush()?;
        Ok(true)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), ResetColor, Show, LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meter_scale_and_states() {
        assert!(meter_line("app", None, 80).1.contains("n/a"));
        assert!(meter_line("app", Some(0.0), 80).1.contains("silent"));
        assert!(meter_line("app", Some(0.1), 80).1.contains("-20.0"));
        assert_eq!(
            meter_line("app", Some(1.0), 80).1.matches('█').count(),
            BAR_WIDTH
        );
    }

    #[test]
    fn compact_view_keeps_the_application_name() {
        let (_, row) = meter_line("Discord.exe [active]", Some(0.5), 24);
        assert!(fit(&row, 24).contains("Discord.exe"));
    }

    #[test]
    fn failed_session_query_keeps_the_device_visible() {
        let mut monitor = Monitor::default();
        monitor.playback.push(crate::audio::Output {
            id: "output:test".into(),
            name: "Remote Audio".into(),
            sessions: Err(windows::Win32::Foundation::E_ACCESSDENIED.into()),
        });
        let text = rows(&monitor, 80)
            .into_iter()
            .map(|(_, row)| row)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("Remote Audio"));
        assert!(text.contains("Sessions unavailable"));
        assert!(!text.contains("No playback devices"));
    }

    #[test]
    fn names_fit_even_with_wide_characters_or_controls() {
        assert_eq!(fit("A\n漢B", 3), "A漢");
        assert_eq!(fit("A漢", 2), "A");
        assert_eq!(fit("Mic\x1b[2J", 50), "Mic[2J");
    }
}
