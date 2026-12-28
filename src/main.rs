#[cfg(windows)]
mod audio;
#[cfg(windows)]
mod display;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use std::io::{self, IsTerminal};
    use std::process::ExitCode;

    let terminal = io::stdout().is_terminal() && io::stdin().is_terminal();
    let args: Vec<_> = std::env::args().skip(1).collect();
    let live = match args.as_slice() {
        [] => terminal,
        [arg] if arg == "--once" => false,
        [arg] if arg == "--watch" => true,
        [arg] if arg == "--help" || arg == "-h" => {
            println!(
                "cDuck {} | Read-only Windows audio meters",
                env!("CARGO_PKG_VERSION")
            );
            println!("  --once    Print one snapshot and exit (default when redirected)");
            println!("  --watch   Refresh until stopped (default in a terminal)");
            return ExitCode::SUCCESS;
        }
        _ => {
            eprintln!("Usage: cDuck [--once | --watch | --help]");
            return ExitCode::from(2);
        }
    };

    match run(live, terminal) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("cDuck: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn run(live: bool, terminal: bool) -> Result<(), Box<dyn std::error::Error>> {
    use std::time::{Duration, Instant};

    windows::core::init_mta()?;
    let mut monitor = audio::Monitor::default();
    let mut screen = if live && terminal {
        Some(display::Screen::open()?)
    } else {
        None
    };
    let mut next_scan = Instant::now();

    loop {
        if Instant::now() >= next_scan {
            if let Err(error) = monitor.rescan() {
                if !live {
                    return Err(error.into());
                }
                monitor
                    .warnings
                    .push(format!("Windows audio unavailable, retrying: {error}"));
            }
            next_scan = Instant::now() + Duration::from_secs(1);
        }

        // Read several times per frame so a brief peak between redraws is visible.
        let frame_end = Instant::now() + Duration::from_millis(100);
        monitor.reset_peaks();
        loop {
            monitor.sample();
            if Instant::now() >= frame_end {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        if let Some(screen) = &mut screen {
            if !screen.draw(&monitor)? {
                break;
            }
        } else {
            display::print_snapshot(&monitor)?;
            if !live {
                break;
            }
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("cDuck requires Windows Core Audio.");
    std::process::ExitCode::FAILURE
}
