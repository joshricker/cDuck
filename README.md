# cDuck

cDuck is a Windows audio ducker in development. The goal is to lower games and music
when you or someone in voice chat speaks, then restore the previous volume.

**Version 0.1.0 is a read-only audio check.** It lists playback devices, their app
sessions, and available inputs. It exits after one scan. It doesn't record audio,
monitor speech, or change any volume.

## Run it

Use Windows with [stable Rust](https://rust-lang.org/tools/install/) and the
[C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
with the **Desktop development with C++** workload. Open the project folder in
VS Code, choose **Terminal → New Terminal**, and run

```powershell
cargo run
```

Cargo downloads dependencies on the first build. For a standalone Windows build,
run `cargo build --release`. Open PowerShell in the project folder and run
`.\target\release\cDuck.exe` to keep the output visible.

## Check a voice call

1. Start an app playing audio on this PC. Run cDuck and look under its playback device.
2. Join a Discord voice channel on the same PC. Run cDuck again.
3. Leave and rejoin, then restart Discord. Run cDuck after each change and compare
   which sessions appear.

An app can have several sessions. An **active** session has a running audio stream
that can still be silent. The process ID (PID) can change when you restart an app.
Use it for troubleshooting only.

Remote Desktop may show **Remote Audio** and no microphone. The VM only sees sound
devices and apps available in its own Windows session. To check your physical
headset and games, run the release executable on the PC where you use them.

## Project files

| File | Purpose |
| --- | --- |
| `src/main.rs` | Starts the program and reports errors. |
| `src/audio.rs` | Asks Windows Core Audio for devices and playback sessions. |
| `Cargo.toml` | Defines the application, version, and dependencies. |
| `Cargo.lock` | Records the exact dependency versions used for this build. |
| `.gitignore` | Keeps generated files in `target/` out of Git. |

Run `cargo test` to check process naming, `cargo fmt --check` to check formatting,
and `cargo clippy --all-targets -- -D warnings` to check for common Rust mistakes.

## Planned behavior

- Use the microphone and Discord as independent triggers.
- Find new Discord sessions after restarts and voice channel changes.
- Lower selected apps or all playback except triggers, including newly opened apps.
- Restore volume smoothly after all triggers go quiet.
