# cDuck

cDuck is a Windows audio ducker in development. The goal is to lower games and music
when you or someone in voice chat speaks, then restore the previous volume.

**Version 0.3.0 detects saved triggers.** It reads peak levels from Windows for
each playback session and available input. It doesn't record audio or change
volume. All sound can move a meter, including Discord notifications.

## Run it

Use Windows with [stable Rust](https://rust-lang.org/tools/install/) and the
[C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
with the **Desktop development with C++** workload. Open the project folder in
VS Code, choose **Terminal → New Terminal**, and run

```powershell
cargo run
```

Cargo downloads dependencies on the first build. Press **Q** or **Esc** to exit.
Use the **Up** and **Down** arrows to scroll if the list is longer than the window.

| Command | Result |
| --- | --- |
| `cargo run` | Live meters in the terminal |
| `cargo run -- --once` | One text snapshot, then exit |
| `cargo run -- --watch` | Continuous output even when using a pipe |
| `cargo run -- --settings` | Create a settings file if needed and print its location |
| `cargo build --release` | Build `target\release\cDuck.exe` for Windows |

When input or output is redirected, cDuck defaults to one plain-text snapshot.

## Saved triggers

The default profile watches every Discord.exe session and the Windows default
communications microphone. The status shows which sources cross their thresholds.
The settings file lives in `%APPDATA%\cDuck\settings.json`. Use `--settings`
to generate it, edit the file, then restart cDuck. Use the IDs printed by
`--once` for other apps or a particular microphone. `input:default` follows the
current communications device. The default trigger requires about 40 ms above
−38 dBFS, with 30 ms smoothing and no extra gain.

## Read the meters

The bars show the loudest sampled peak in roughly the last 100 milliseconds.
The scale runs from −60 to 0 dBFS. A value closer to zero means louder audio.
**Silent** means Windows reported zero. **n/a** means the meter couldn't provide
a reading. An **active** stream can still be silent.

Windows may only update a microphone meter while an app is using the input.
Test it during a call. The level alone can't tell you if Discord is transmitting.

## Check a voice call

1. Start cDuck. Play and pause a video on the same PC. Watch the browser meter.
2. Join a Discord voice channel. Watch Discord's meters when someone else speaks,
   then watch the microphone when you speak.
3. Leave and rejoin the channel. Restart Discord and join again. Keep cDuck open
   and check that the meter responds each time someone speaks.

cDuck scans for devices and sessions about once a second. One app can have
several sessions. Its process ID (PID) can change after a restart. An old session
may stay idle while a new one becomes active.

Remote Desktop may show **Remote Audio** and no microphone. The VM only sees sound
devices and apps available in its own Windows session. To check your physical
headset and games, run the release executable on the PC where you use them.

## Project files

| File | Purpose |
| --- | --- |
| `src/main.rs` | Handles command-line options and schedules meter updates. |
| `src/audio.rs` | Finds devices and app sessions and reads Windows peak meters. |
| `src/config.rs` | Saves and checks settings and profiles. |
| `src/trigger.rs` | Matches sessions to triggers and checks their levels. |
| `src/display.rs` | Draws the meters and handles keyboard controls. |
| `Cargo.toml` | Defines the application, version, and dependencies. |
| `Cargo.lock` | Records the exact dependency versions used for this build. |
| `.gitignore` | Keeps generated files in `target/` out of Git. |

Run `cargo test` to check process naming, meters and display, `cargo fmt --check` to check formatting,
and `cargo clippy --all-targets -- -D warnings` to check for common Rust mistakes.

## Planned behavior

- Lower selected apps or all playback except triggers, including newly opened apps.
- Restore volume smoothly after all triggers go quiet.
