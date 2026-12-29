# Building cDuck

Use Windows x64 with [stable Rust](https://rust-lang.org/tools/install/) and the
[C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
with the **Desktop development with C++** workload. The desktop window uses
the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).
Clone the repository or extract a source ZIP. Open the project folder in
PowerShell or in VS Code's terminal and run

```powershell
cargo run --locked
```

Cargo downloads dependencies on the first build. To run cDuck without a
terminal, quit cDuck from its tray menu and run `cargo build --release --locked`.
Open `target\release\cDuck.exe` or copy it to a permanent folder before
turning on [Start with Windows](docs/GUIDE.md#start-with-windows).
The executable embeds the window, artwork and tray icon.

| Command | Result |
| --- | --- |
| `cargo run` | Open the desktop window |
| `cargo run -- --once` | One text snapshot, then exit |
| `cargo run -- --watch` | Continuous output even when using a pipe |
| `cargo run -- --settings` | Create a settings file if needed and print its location |
| `cargo run -- --duck` | Start ducking in an interactive terminal. Press Q to restore and exit |
| `cargo build --release --locked` | Build `target\release\cDuck.exe` for Windows |
| `.\tools\package.ps1` | Build the Windows x64 ZIP, its matching source ZIP and checksums in `target` |

For the interactive console, press **Q** or **Esc** to exit and use the
**Up** and **Down** arrows to scroll. Quit the desktop app before using
`--duck`. Only one controller runs per Windows session.

## Packaging for Windows x64

The **Windows checks** workflow runs on pushes and pull requests. It
checks formatting, tests, Clippy and the release build, links the
portable executable, then checks the version and exercises the UI
against temporary settings. It never publishes a release. Run the
desktop check locally with `node .github/tests/desktop.cjs target/release/cDuck.exe`
after building in a Git checkout.

Run `.\tools\package.ps1` in PowerShell 7 on a Windows x64 MSVC host.
Packaging includes the Rust toolchain's standard library notices. If you
installed a minimal toolchain, run `rustup component add rust-docs` first. Use
`-OutputDirectory target\preview` to keep a local build separate from
previously packaged files. Distribute both ZIPs together for each version.
Both include the unmodified GNU GPL v3 text and the
[WebView2 additional permission](WEBVIEW2-EXCEPTION.txt).

- `cDuck-v<version>-windows-x64.zip` contains the app, illustrated guides,
  changelog, GNU GPL version 3, third-party notices and the Rust standard
  library's `COPYRIGHT-library.html`.
- `cDuck-v<version>-source.zip` contains the project files selected by
  `Cargo.toml`, build scripts, this guide and the original Windows dependency
  archives under `crates/`. Each `.crate` is a gzip-compressed tar archive.
  Extract the source ZIP and run `cargo build --release --locked` in its root
  to rebuild. Cargo uses its own cache and downloads missing packages.
- `cDuck-v<version>-SHA256SUMS.txt` lists the SHA-256 hash of each ZIP.
  Upload all three files to the same release. To verify a downloaded ZIP,
  run `Get-FileHash -Algorithm SHA256` followed by the file path in PowerShell
  and compare the result with the line for that file.

When bumping the version in `Cargo.toml`, update the source badge in
`docs/images/version.svg`, its alt text in `README.md` and the changelog.
Use sample app and device names for screenshots. List any new images in
`Cargo.toml` so relative links work in both ZIPs.

The script remaps local build paths and checks the executable version.
`tools/notices.ps1` reads license
files from the locked Cargo dependencies. The three WebView2 bindings share
the [upstream MIT license](https://github.com/wravery/webview2-rs/blob/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE)
in `tools/webview2-rs-LICENSE` because their crates omit the workspace license.

The MSVC build links the x64 loader from
[Microsoft.Web.WebView2 1.0.3800.47](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47).
The SDK license and notices live in `tools/WebView2-SDK-LICENSE.txt` and
`tools/WebView2-SDK-NOTICE.txt`. Packaging copies both into the Windows
notices file. When updating the loader, compare it to the SDK's
`build/native/x64/WebView2LoaderStatic.lib`, refresh both notices and
update the SDK version and SHA-256 in `tools/notices.ps1`.

## Console and profiles

The default profile watches every Discord.exe session and the Windows default
communications microphone. The status shows which sources cross their thresholds.
For manual configuration, quit cDuck, use `--settings`
to create the file, edit it, then restart cDuck. Use the IDs printed by
`--once` for other apps or a particular microphone. `input:default` follows the
current communications device. The default trigger requires about 40 ms above
−38 dBFS, with 30 ms smoothing and no extra gain.

The read-only `--once` and `--watch` commands use ordinary Windows meters
even when the desktop profile uses isolated app audio or direct mic metering.
Run cDuck in the Windows session that owns the audio devices.

## Project files

| File | Purpose |
| --- | --- |
| `src/main.rs` | Handles command-line options and schedules meter updates. |
| `src/desktop.rs` | Hosts the embedded window, tray icon and keyboard shortcut. |
| `src/shortcut.rs` | Validates the toggle key and registers the Windows shortcut. |
| `src/desktop/cue.rs` | Generates and plays the selected shortcut sounds locally. |
| `src/desktop/indicator.rs` | Renders the listening, paused and ducking tray states. |
| `src/worker/outputs.rs` | Tracks playback endpoints and applies optional rules on a default output change. |
| `src/app_icons.rs` | Extracts and caches local app icons off the audio thread. |
| `src/profile_io.rs` | Handles profile JSON validation and native file dialogs. |
| `src/mixer/recovery.rs` | Inspects pending restores and rechecks live volumes before a manual restore. |
| `src/startup.rs` | Manages the optional per-user sign-in shortcut. |
| `src/worker.rs` | Runs the audio engine independently of the window. |
| `src/worker/diagnostics.rs` | Tracks recent changes and prepares live trigger, session and device readings. |
| `src/report.rs` | Builds a text report from allowed fields and opens the Windows save dialog. |
| `src/updates.rs` | Schedules desktop update checks and manages download and install actions. |
| `src/updates/` | Checks GitHub release metadata and ZIP contents, replaces the executable and restarts cDuck. |
| `ui/` | Contains the interface, styles and duck artwork. |
| `src/audio.rs` | Finds devices and app sessions and reads Windows peak meters. |
| `src/app_audio.rs` | Isolates playback for selected trigger processes. |
| `src/capture.rs` | Reads and releases Windows audio packets for both optional meter modes. |
| `src/mic.rs` | Opens selected microphones for optional direct metering. |
| `src/pcm.rs` | Measures the loudest sample across audio channels. |
| `src/config.rs` | Saves and checks settings and profiles. |
| `src/trigger.rs` | Matches sessions to triggers and checks their levels. |
| `src/engine.rs` | Applies target rules, hold time and fade curves. |
| `src/mixer.rs` | Controls and restores individual playback volumes. |
| `src/display.rs` | Draws the meters and handles keyboard controls. |
| `Cargo.toml` | Defines the application, version, and dependencies. |
| `Cargo.lock` | Records the exact dependency versions used for this build. |
| `.gitignore` | Keeps generated files in `target/` out of Git. |

## Checks

Run `cargo test --locked`, `cargo fmt --check` and
`cargo clippy --locked --all-targets -- -D warnings` for the automated checks.
With cDuck closed and a Windows playback device available, run the local
Windows tests separately from the GitHub check.

```powershell
cargo test --locked -- --ignored --test-threads=1 isolate_this_silent_process isolated_process_is_shared isolated_windows_session rediscover_after_rejoin worker_publishes_detail worker_recovery_window
```

They use private, silent sessions, simulated push-to-talk input and a test
process that reconnects and restarts. The isolation tests use only the
silent test executable and require process loopback support. Check actual
speech, game playback, the key binding and microphone in a Discord call.

With a playback device connected, preview both cues for each **Sound style**
in Settings. Save a style, preview another, then cancel. Send cDuck to the
tray and check that the shortcut plays the saved pair. Listen for one
rising sound on enable and two falling sounds on pause, even when holding
the key. Disable the sounds and restart to check that the key still works
silently and that the style is remembered. Check that the tray switch and
push to talk remain silent too.

### Settings layout

Check both themes at 1080×746 and 800×600. The default Settings view
should fit without scrolling. Disable the shortcut and check that its
saved key and sound stay visible but inactive. Expand **Output devices**
with several long names. Check that **Save** and **Cancel** stay visible
as you scroll and that opening a trigger still shows the smaller dialog.

Check 640×480 and compact mode at 350×240. Move the compact window to a
display with a different scale and expand it. Check that the controls
stay on screen. Try each accent in both themes, cancel and save, then
reopen Settings to check the saved values.

With the on-screen indicator off, run a preview and check the tray tooltip.
Enable the indicator and repeat. Verify the panel follows the active
monitor, passes clicks through, leaves focus alone and disappears on idle.
Check an installed Discord client's icon before joining a call and again
after restarting Discord.

### Tray and power transitions

Start minimized with an isolated settings folder. Check that the tray
controls work before WebView2 loads. Open the window, send it back to the
tray and wait at least 10 seconds. Check that reopening restores the
interface and that a hidden Settings draft is retained. Test sleep and
hibernation during a fade, then reconnect an output and a microphone.
Check the original app levels and verify Discord can trigger another fade.

### Output switching

With two outputs connected, verify **Automatic switching** starts off.
Set speakers to **Pause ducking** and the headset to **Enable with** a
second profile. Send cDuck to the tray. Change the Windows default output
during ducking and check volume restoration, profile and tray state. Toggle
manually and wait a few seconds to check that later scans respect the
override. Disable switching, save and restart. Check that the saved rules
are still present but inactive. The interactive `--duck` command follows
enabled output rules too.

Give two outputs the same name. Assign each with **Use current**, then
swap them and verify that actions and profiles follow the roles. Save,
restart and check both outputs again. A disconnected assignment should
remain visible until cleared and the same device cannot fill both roles.

### Updates

Run `cargo test --locked github_download_and_verify -- --ignored --nocapture`
to check the public release and verify the Windows ZIP in memory. This
contacts GitHub and never runs the downloaded program. Running **all**
ignored tests also performs this download.

For each stable release, use a `vX.Y.Z` tag, keep the package script's exact
`cDuck-vX.Y.Z-windows-x64.zip` filename and upload the matching source and
checksums. Check that GitHub reports a SHA-256 digest for the ZIP. The
updater requires that digest and a matching Windows product version.
The global `updates` preference defaults to `check`, including on upgrade.
Use `manual` to opt out or `download` to fetch verified ZIPs in the background.
Before testing an install, use a disposable app folder and set
`CDUCK_DATA_DIR` to a separate test directory. Verify the old executable's
backup, saved profiles and restored volumes after restart.

### Voice call

1. With ducking enabled, play music and join a Discord voice channel.
2. Have someone else speak, then speak yourself. The music should get quieter
   each time. Discord should stay at its original volume.
3. Leave and rejoin the channel, then fully quit Discord and reopen it. Keep
   cDuck running and check that both triggers work without selecting them again.
4. Open another playback app mid-call in **All except triggers** mode. Check
   that it ducks too. Pause ducking and check the original volumes return.
5. Open **Diagnostics** and compare the active trigger and playback volumes
   with what you heard. Switch audio devices and check the activity list.
   Export a report and verify that it contains no names, paths or bindings.
6. With two apps playing at comfortable levels, open **Volume recovery**
   during ducking and restore one session. Only that session should recover.
   After silence, trigger again and check that both apps duck.
7. Switch profiles from the tray. Check that the old volumes return and the
   new triggers take effect. Reopen cDuck and verify the selected profile.

If you use Remote Desktop, the session may only expose **Remote Audio**.
Use a PC with a local headset for the final call check.
