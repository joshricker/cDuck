#[cfg(windows)]
mod audio;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use std::process::ExitCode;

    println!("cDuck {} | Windows audio check", env!("CARGO_PKG_VERSION"));
    println!("Read-only. No recording or volume changes.");

    if let Err(error) = audio::print_inventory() {
        eprintln!("Could not read Windows audio devices: {error}");
        return ExitCode::FAILURE;
    }

    println!("\nTo check Discord, join a call on this PC and run cDuck again.");
    ExitCode::SUCCESS
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("cDuck requires Windows Core Audio.");
    std::process::ExitCode::FAILURE
}
