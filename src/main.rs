// Copyright (C) 2026 Codec
// SPDX-License-Identifier: GPL-3.0-only
// Additional permission under GPL section 7 in WEBVIEW2-EXCEPTION.txt.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod app_audio;
#[cfg(windows)]
mod app_icons;
#[cfg(windows)]
mod audio;
#[cfg(windows)]
mod capture;
#[cfg(windows)]
mod config;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod display;
#[cfg(windows)]
mod engine;
#[cfg(windows)]
mod file_dialog;
#[cfg(windows)]
mod mic;
#[cfg(windows)]
mod mixer;
#[cfg(windows)]
mod pcm;
#[cfg(windows)]
mod profile_io;
#[cfg(windows)]
mod push_to_talk;
#[cfg(windows)]
mod report;
#[cfg(windows)]
mod shortcut;
#[cfg(windows)]
mod startup;
#[cfg(windows)]
mod trigger;
#[cfg(windows)]
mod updates;
#[cfg(windows)]
mod upgrade;
#[cfg(windows)]
mod worker;

#[cfg(windows)]
fn show_error(details: &str) {
    use windows::{
        Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
        core::{HSTRING, w},
    };
    let text = HSTRING::from(details);
    // SAFETY: Both strings are valid for the duration of the modal dialog.
    unsafe { MessageBoxW(None, &text, w!("cDuck"), MB_OK | MB_ICONERROR) };
}

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use std::io::{self, IsTerminal};
    use std::process::ExitCode;

    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.is_empty() {
        if let Err(error) = desktop::run() {
            show_error(&format!("Could not start cDuck.\n\n{error}"));
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    #[cfg(not(debug_assertions))]
    {
        use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        // SAFETY: The release GUI has no console by default. Reuse the
        // invoking terminal only when a command-line option was requested.
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    let terminal = io::stdout().is_terminal() && io::stdin().is_terminal();
    let duck = args == ["--duck"];
    let live = match args.as_slice() {
        [arg] if arg == "--duck" && terminal => true,
        [arg] if arg == "--duck" => {
            eprintln!("Use --duck in an interactive terminal so you can exit with Q.");
            return ExitCode::from(2);
        }
        [arg] if arg == "--once" => false,
        [arg] if arg == "--watch" => true,
        [arg] if arg == "--settings" => {
            return match show_settings() {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("Could not load settings: {error}");
                    ExitCode::FAILURE
                }
            };
        }
        [arg] if arg == "--help" || arg == "-h" => {
            println!("cDuck {} | Windows audio ducker", env!("CARGO_PKG_VERSION"));
            println!("  No arguments open the desktop window");
            println!("  --once    Print one snapshot and exit");
            println!("  --watch   Refresh until stopped");
            println!(
                "  --duck    Enable volume control in an interactive terminal. Q restores and exits."
            );
            println!("  --settings   Create the default profile if missing and show its path");
            println!("Copyright (C) 2026 Codec. No warranty. You may modify and redistribute");
            println!("cDuck under GNU GPL version 3 only. See LICENSE and WEBVIEW2-EXCEPTION.txt.");
            return ExitCode::SUCCESS;
        }
        _ => {
            eprintln!("Usage: cDuck [--once | --watch | --duck | --settings | --help]");
            return ExitCode::from(2);
        }
    };

    match run(live, terminal, duck) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("cDuck: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn show_settings() -> std::io::Result<()> {
    let dir = config::state_dir()?;
    let path = dir.join("settings.json");
    let settings = config::Settings::load(&dir)?;
    if !path.exists() {
        settings.save(&dir)?;
    }
    println!("{}", path.display());
    Ok(())
}

#[cfg(windows)]
fn run(live: bool, terminal: bool, duck: bool) -> Result<(), Box<dyn std::error::Error>> {
    use std::time::{Duration, Instant};

    windows::core::init_mta()?;
    let dir = config::state_dir()?;
    let mut settings = config::Settings::load(&dir)?;
    let mut controller = duck.then(|| engine::Controller::new(&dir)).transpose()?;
    let mut enabled = duck;
    let mut output = String::new();
    let mut detector = trigger::Detector::default();
    let mut monitor = audio::Monitor::default();
    let mut screen = if live && terminal {
        Some(display::Screen::open(duck)?)
    } else {
        None
    };
    let mut next_scan = Instant::now();
    let mut reduction = 0.0;
    let mut held = false;

    loop {
        if Instant::now() >= next_scan {
            if let Err(error) = monitor.rescan() {
                if !live {
                    return Err(error.into());
                }
                monitor
                    .warnings
                    .push(format!("Windows audio unavailable, retrying: {error}"));
            } else if let Some(control) = controller.as_mut() {
                if output != monitor.default_output {
                    output.clone_from(&monitor.default_output);
                    if let Some(action) = settings.output_action(&output) {
                        enabled = action.enabled;
                        if let Some(index) = action.profile {
                            settings.active = index;
                        }
                        detector = trigger::Detector::default();
                        held = false;
                        reduction = 0.0;
                        control.reset(&monitor);
                    }
                } else if !enabled {
                    control.reset(&monitor);
                }
            }
            next_scan = Instant::now() + Duration::from_secs(1);
        }

        let profile = settings.profile();
        // Read several times per frame so a brief peak between redraws is visible.
        let frame_end = Instant::now() + Duration::from_millis(100);
        monitor.reset_peaks();
        loop {
            monitor.sample(profile, enabled);
            let now = Instant::now();
            detector.tick(profile, &monitor, now);
            if let Some(control) = controller.as_mut().filter(|_| enabled) {
                held = profile
                    .push_to_talk
                    .is_some_and(|key| key.held(push_to_talk::down));
                reduction = control.tick(profile, &monitor, &detector.firing, now, held);
            }
            if Instant::now() >= frame_end {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        monitor.trigger_status = format!(
            "{} | {}",
            profile.name,
            if duck && !enabled {
                "Paused for this output".to_owned()
            } else if held {
                "Push to talk held".to_owned()
            } else if detector.firing.is_empty() {
                "Listening for triggers".to_owned()
            } else {
                format!("Triggered by {}", detector.firing.join(", "))
            }
        );
        if let Some(control) = &controller {
            let status = control
                .warning()
                .unwrap_or_else(|| format!("{:.0}% reduction", reduction * 100.0));
            monitor.trigger_status = format!("{status} | {}", monitor.trigger_status);
        }
        if let Some(screen) = &mut screen {
            if !screen.draw(&monitor, enabled)? {
                break;
            }
        } else {
            display::print_snapshot(&monitor)?;
            if !live {
                break;
            }
        }
    }
    if let Some(control) = &mut controller {
        control.reset(&monitor);
    }
    Ok(())
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("cDuck requires Windows Core Audio.");
    std::process::ExitCode::FAILURE
}
