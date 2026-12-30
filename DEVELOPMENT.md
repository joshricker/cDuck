# Building cDuck

Use Windows x64 with [stable Rust](https://rust-lang.org/tools/install/)
(`x86_64-pc-windows-msvc`) and the
[C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
with the **Desktop development with C++** workload. The desktop window uses
the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).
Clone the repository or extract the release's **-source.zip**. In the
folder containing `Cargo.toml`, open PowerShell. Install the Rust documentation
component for the standard library notices embedded in every build, then
start a debug build.

```powershell
rustup component add rust-docs
cargo run --locked
```

Cargo downloads missing dependencies on the first build. Choose
**Quit cDuck** in the tray before rebuilding or testing a second copy. Closing
the window normally keeps the controller running. For the standalone
executable with the C runtime linked in, see
[Packaging for Windows x64](#packaging-for-windows-x64).

## Console and profiles

| Command | Result |
| --- | --- |
| `cargo run --locked` | Open the desktop window |
| `cargo run --locked -- --help` | Show the version and command-line options |
| `cargo run --locked -- --once` | Print one read-only snapshot with source IDs |
| `cargo run --locked -- --watch` | Show read-only levels continuously, including when piped |
| `cargo run --locked -- --settings` | Create settings if needed and print the file path |
| `cargo run --locked -- --duck` | Control real playback levels in an interactive terminal |
| `cargo build --locked --release` | Build `target\release\cDuck.exe` for local use |

For the interactive console, press **Q** or **Esc** to exit and use the
**Up** and **Down** arrows to scroll. Only one controller runs per Windows
session. Run cDuck in the session that owns the audio devices. Read-only
commands use Windows meters even when the desktop profile uses isolated
app audio or direct mic metering.

The default profile watches Discord and the Windows communications
microphone. Both triggers use a −38 dBFS threshold, 40 ms confirmation,
30 ms smoothing and no extra gain. Discord isolation starts on. To edit
a profile by hand, quit cDuck and run the `--settings` command above. Edit the file, then
restart cDuck. Use the IDs from `--once` for other apps or a specific
microphone. `input:default` follows the communications microphone.

To try a fresh profile, open a separate PowerShell session in the project
folder. Set a new data directory before launching the app.

```powershell
$env:CDUCK_DATA_DIR = Join-Path $env:TEMP ("cDuck-" + [guid]::NewGuid())
cargo run --locked
```

This keeps settings and volume history separate from `%APPDATA%\cDuck`.
Ducking still affects real audio sessions. Quit cDuck and close the
test terminal to return to your normal settings.

## Packaging for Windows x64

Use PowerShell 7 on a Windows x64 MSVC host. If you installed a minimal
toolchain, run `rustup component add rust-docs` first for the Rust library
notices. After [running the checks](#checks), package the tested files.

```powershell
.\tools\package.ps1 -OutputDirectory target\preview
```

The script links the C runtime statically, remaps local build paths and
checks the executable version. The app embeds its interface and artwork
and uses the installed WebView2 Runtime. No installer is needed. Extract
the Windows ZIP to a permanent folder before enabling
[Start with Windows](docs/GUIDE.md#start-with-windows).

The command writes three files to `target\preview`. Omit
`-OutputDirectory` to use Cargo's target directory. Upload all three to
the same GitHub release. Both ZIPs include the GNU GPL v3 text and the
[WebView2 additional permission](WEBVIEW2-EXCEPTION.txt).

- `cDuck-v<version>-windows-x64.zip` contains the app, illustrated guides,
  changelog, GNU GPL version 3, third-party notices and the Rust standard
  library's `COPYRIGHT-library.html`.
- `cDuck-v<version>-source.zip` contains the project files selected by
  `Cargo.toml`, build scripts, this guide and the original Windows dependency
  archives under `crates/`. Each `.crate` is a gzip-compressed tar archive.
  Run `cargo build --locked --release` in the extracted folder to rebuild.
  Cargo uses its own cache and downloads missing packages. It does not
  automatically use the bundled archives.
- `cDuck-v<version>-SHA256SUMS.txt` lists the SHA-256 hash of each ZIP.
  Run `Get-FileHash -Algorithm SHA256 .\target\preview\*.zip` and compare
  each result with the line for that file.

When bumping the version in `Cargo.toml`, keep the cDuck entry in
`Cargo.lock`, the badge in `docs/images/version.svg`, the badge text
and download link in `README.md`, the user guide, the bug report
template and the changelog in sync. Use
sample app and device names for screenshots. List new images in
`Cargo.toml` and check links in both extracted ZIPs.

### Dependency notices

`build.rs` compresses the GPL, the WebView2 permission, third-party notices
and the active Rust toolchain's library notices into the executable.
Settings → About cDuck reads them on demand, including after an in-app update.
The Windows ZIP also carries copies for reading outside the app.

`tools/notices.ps1` reads license files from the locked Cargo dependencies.
After changing dependencies, fetch them with a locked build and refresh
the checked-in copy in PowerShell 7. Review the diff, rebuild and run
the checks. Packaging and CI check the file for changes.

```powershell
./tools/notices.ps1 -Destination tools/ThirdPartyNotices.txt
./tools/notices.ps1 -Check
```

The three WebView2 bindings share
the [upstream MIT license](https://github.com/wravery/webview2-rs/blob/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE)
in `tools/webview2-rs-LICENSE` because their crates omit the workspace license.

The MSVC build links the x64 loader from
[Microsoft.Web.WebView2 1.0.3800.47](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47).
The SDK license and notices live in `tools/WebView2-SDK-LICENSE.txt` and
`tools/WebView2-SDK-NOTICE.txt`. Packaging copies both into the Windows
notices file. When updating the loader, compare it to the SDK's
`build/native/x64/WebView2LoaderStatic.lib`, refresh both notices and
update the SDK version and SHA-256 in `tools/notices.ps1`.

## Project files

| File | Purpose |
| --- | --- |
| `src/main.rs` | Handles command-line options and schedules meter updates. |
| `src/desktop.rs` | Hosts the embedded window, tray icon and keyboard shortcut. |
| `src/shortcut.rs` | Validates the toggle key and registers the Windows shortcut. |
| `src/desktop/cue.rs` | Generates built-in sounds, caches separate saved and preview sounds and plays shortcut feedback. |
| `src/desktop/cue/decode.rs` | Decodes local WAV, MP3 and Ogg clips to 16-bit PCM with Symphonia and symphonia-opus. |
| `src/desktop/indicator.rs` | Renders tray states and the tooltip with the active trigger, reduction and profile. |
| `src/desktop/overlay.rs` | Renders the click-through indicator and its preview at the selected scale, opacity and position. |
| `ui/indicator.js`, `ui/indicator.css` | Edit the indicator layout and position, preview it on the desktop and save with Settings. |
| `ui/about.js`, `ui/about.css` | Show version highlights and the offline license reader. |
| `src/upgrade.rs` | Preserve settings before upgrades and remember when the user dismisses What's new. |
| `src/desktop/display.rs` | Fits the desktop window to the display work area as scaling changes. |
| `src/desktop/power.rs` | Forwards sleep, resume and shutdown notifications to the audio worker. |
| `src/worker/outputs.rs` | Tracks playback endpoints and applies optional rules on a default output change. |
| `src/app_icons.rs` | Extracts and caches local app icons off the audio thread. |
| `src/app_icons/discord.rs` | Looks up the installed Discord, PTB or Canary icon between calls. |
| `src/push_to_talk.rs` | Checks the selected push-to-talk binding. |
| `src/profile_io.rs` | Handles profile JSON imports and exports. |
| `src/file_dialog.rs` | Opens native file dialogs for profile transfers and shortcut sounds. |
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
| `src/mixer.rs` | Records pending changes before adjusting playback volumes and restores matching sessions. |
| `src/mixer/crash.rs` | Tests an interrupted fade with a subprocess and simulated sliders. |
| `src/display.rs` | Draws the console meters and handles keyboard controls. |
| `Cargo.toml` | Defines the application, version, and dependencies. |
| `Cargo.lock` | Records the exact dependency versions used for this build. |
| `.gitignore` | Keeps generated files in `target/` out of Git. |

## Checks

Run these commands from the project root. The default tests include an
abrupt subprocess exit partway through a fade. That test uses real
recovery files with simulated volume changes.

```powershell
cargo fmt --check
cargo test --locked
./tools/notices.ps1 -Check
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked --release
```

On pushes, pull requests and manual runs, the **Windows checks** workflow
runs these commands, links the portable executable and checks its version.
It also checks UI defaults and controls against temporary settings. It
never publishes a release. With Node.js installed, repeat the UI check
from a Git checkout after building.

```powershell
node .github/tests/desktop.cjs target/release/cDuck.exe
```

### Windows integration tests

Quit cDuck so the tests can use the audio controller. Run the tests one
at a time. The first command exercises the worker and process isolation
without playing audio. The isolation tests require Windows process
loopback support. The second command needs a default playback device.
It uses private, silent sessions and simulated push-to-talk input to
test volume changes, reconnects and a process restart.

```powershell
cargo test --locked -- --ignored --test-threads=1 isolate_this_silent_process isolated_process_is_shared worker_publishes_detail worker_recovery_window
cargo test --locked -- --ignored --test-threads=1 isolated_windows_session rediscover_after_rejoin
```

### Shortcut sounds

With a playback device connected, preview both cues for each built-in **Sound style**
in Settings. Save a style, preview another, then cancel. Send cDuck to the
tray and check that the shortcut plays the saved pair. Listen for one
rising sound on enable and two falling sounds on pause, even when holding
the key. Disable the sounds and restart to check that the key still works
silently and that the style is remembered. Check that the tray switch and
push to talk remain silent too.

For **Custom**, choose a WAV for On and an Ogg file for Off. Preview
both, save, restart and toggle rapidly. Replace one with an MP3 and
cancel. Verify the saved pair is unchanged. Remove one selection, save
and check that only that direction plays Glass. Test missing and invalid
files with disposable copies. Check the warning beside the missing file.
Start a long preview and click the same button again to stop it. Try
zero and half volume, then save and check the real shortcut. Check that
exported profiles omit paths.

The compressed files under `tests/sounds` are original one-second stereo
sine tones for decoder tests. The tests check frequency on both channels,
sample rate and duration without using a playback device. Only the source
archive includes these fixtures.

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

With the default Gold accent and **On-screen indicator**
off, click **Preview for 2s**. Check the trigger, reduction and profile in
the tray tooltip. Enable the indicator and repeat. Verify that it uses the
saved accent, follows the active monitor, passes clicks through, leaves
focus alone and disappears on idle.

In **Settings → On-screen indicator → Customize**, try **Icon only** with
zero background opacity. Drag the sample, then use **Preview on screen**.
Check that it updates as you move it, times out after five seconds and
leaves audio alone. Cancel and check that the old settings return. Save a
custom layout with **Source** hidden, restart and check it again. With two
displays, try both display options and different Windows scale factors.

With the indicator enabled, clear **While ducking**. Mute shortcut sounds
and toggle ducking rapidly while in the tray. Only the most recent state
should appear, for two seconds by default. Try **On/off duration** at
0.5 and 10 seconds and verify both the preview and the live notification.
Ordinary ducking should keep following the trigger. Switch between outputs configured to
enable and pause ducking. Check for **Output switch** only when the state
changes. Uncheck each event in turn and verify the rule or shortcut
still works silently. Preview each sample with **Enabled** off and verify
that the controller state and app volumes stay unchanged.

Check an installed Discord client's icon before joining a call and again
after restarting Discord.

### Tray and power transitions

1. In a test profile, enable **Start minimized**. Quit and reopen cDuck.
   Check that the tray controls work before WebView2 loads.
2. Open the window with no dialog or pending Undo. Send it back to the
   tray and wait at least 10 seconds. Check that cDuck releases its
   WebView2 processes and a trigger can still lower audio. Reopen the
   window and check the active profile and icons.
3. Repeat with an unsaved Settings change. Check that the draft survives
   and **Cancel** restores the saved appearance.
4. Test sleep and hibernation during a fade. On resume, check the original
   app levels, then disconnect and reconnect a headset and microphone.
   Verify Discord and the microphone can each trigger another fade.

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

Use a disposable data folder with an older settings file. Keep a copy
and compare its bytes with the new `settings.before-v<version>.json`.
Dismiss **What's new** and check that it stays dismissed after a restart.
Open **Settings → About cDuck** from a folder containing only the EXE.
Reopen **What's new** and read all four license documents offline. Check
that returning to Settings keeps any unsaved edits.

Run `cargo test --locked github_download_and_verify -- --ignored --nocapture`
to check the public release and verify the Windows ZIP in memory. This
contacts GitHub and never runs the downloaded program. Running **all**
ignored tests also performs this download.

For each stable release, tag the tested commit `vX.Y.Z` and keep the
package script's exact `cDuck-vX.Y.Z-windows-x64.zip` filename. The updater
checks GitHub's latest stable release, the ZIP size and SHA-256 digest,
and looks for `cDuck.exe` at the archive root. At install time it checks
the Windows product version before replacing the running build.
After publishing, repeat the download test and check that GitHub's digest
matches the packaged ZIP.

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
