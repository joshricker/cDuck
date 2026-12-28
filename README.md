# cDuck

**cDuck v0.7.4** lowers games and music while you hold a push-to-talk key or
when your microphone or voice chat gets loud. It returns each app to its
previous volume when the conversation stops. New profiles isolate Discord
playback and use the Windows microphone meter without opening the mic.
Any sound above the threshold can trigger ducking, including Discord notifications.

## Try it

1. If you have the ZIP, extract it first. Run **cDuck.exe** on the Windows PC
   where you listen to your games and calls. The window uses the
   [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).
   **Ducking starts on** each time you launch the desktop app. Audio stays at
   its normal level until a trigger fires or you run a test.
2. Play a video or some music. Look for the app in **Targets**. The default
   **All except triggers** mode includes new playback apps automatically.
   Use **Exclusions** for apps that should always keep their volume, or choose
   **Selected apps** and **Add target** to lower only specific apps.
3. Click **Test for 2s**. This lowers eligible apps even with the switch off,
   then runs the normal hold and fade back. The default 80% reduction takes
   a Windows mixer slider from 80% to 16% and back.
4. Join a call. Check the Discord and microphone meters in **Triggers**.
   Drag each yellow marker above the background noise and below normal speech.
   Either trigger can lower the other apps.

Press **Ctrl+Shift+D** to pause or resume ducking from any app. Pausing lasts
until you resume or quit cDuck. Closing the window sends
cDuck to the tray by default. Click its tray icon or open the executable again
to bring it back. Choose **Quit cDuck** in Settings or the tray menu to exit.
Open Settings to change the toggle shortcut preference and window behavior.

## Discord audio isolation

**Isolate app audio** starts on for new **Discord.exe** triggers, including
the one in each new profile. It helps prevent game sounds from triggering
ducking during a quiet call. Other apps start with the regular Windows meter.
Existing profiles keep their settings, including the regular meter on profiles
saved before isolation was available.

1. With ducking enabled and a call active, look for **Isolated** under
   **Discord**. To change the setting, click the sliders beside Discord,
   toggle **Isolate app audio**, and click **Save**.
2. Play the game with everyone quiet. Keep your mic below its threshold or
   temporarily switch off the mic trigger. The Discord level should stay
   quiet and the game should return to its usual volume after the fade.
3. Have someone speak. Check that Discord triggers ducking, the game gets
   quieter, and Discord stays at its original volume. Leave and rejoin the
   call to check that the meter reconnects.

This option uses [Windows process loopback](https://learn.microsoft.com/en-us/samples/microsoft/windows-classic-samples/applicationloopbackaudio-sample/)
on Windows 11 or another supported Windows build (20348 or later). It
measures playback from the selected app's audio processes and their child
processes. It discards the audio locally without storing or transmitting
it. The option is saved per trigger. Pausing ducking or
disabling or removing the trigger closes its streams. The read-only
`--once` and `--watch` commands continue to use ordinary Windows meters.

Isolation still responds to audio Discord plays itself, including
notifications and streams. It cannot separate sounds already mixed into the
same playback. If **Cannot read** appears, cDuck retries without using the
normal meter for that process. You can turn isolation off to switch back.
To check whether the overlay contributes, try [disabling Discord's overlay
for the affected game](https://support.discord.com/hc/en-us/articles/217659737-Game-Overlay-101)
and repeat the quiet-call test.

## If the microphone stays silent

1. In **Triggers**, click the sliders beside the mic. Under **Microphone**,
   select the same input you use in Discord. The default communications
   mic can be a different device.
2. Turn on **Direct mic metering** and click **Save**. Leave **Ducking**
   and the microphone trigger on. Speak normally, even outside a call.
   Look for **Direct** under the mic name and a changing **Level** below
   the meter. Adjust **Threshold** only after you see the level move.
3. If you see **Muted**, check the Windows input mute and headset switch.
   **Offline** means the selected input is missing. **Cannot read** includes
   the error and a suggested check. For access errors, check
   [Windows microphone permissions for desktop apps](https://support.microsoft.com/en-us/windows/hardware/drivers/fix-microphone-problems).
   If **Direct** still shows **Silent**, test the same input in Windows
   **Settings → System → Sound → Input**.

Direct metering is optional and off by default, including for existing
profiles. It opens the chosen mic in shared mode, measures the peak across
all channels locally and discards each audio packet. cDuck never saves or
transmits the audio. Windows may show a microphone indicator. The mic can
trigger ducking even if you mute yourself in Discord. Pausing ducking,
disabling the mic trigger or quitting cDuck stops direct metering for that
trigger. Closing to the tray keeps it running.

## Start with Windows

1. Extract the ZIP to a folder where you plan to keep cDuck and open
   **cDuck.exe** from that folder.
2. Click the gear in the upper right, turn on **Start with Windows** and
   click **Save**. This option is off by default.
3. For a quiet launch, also turn on **Start minimized**. cDuck will appear
   in the system tray with ducking enabled.

cDuck adds a shortcut to the
[Startup folder for your Windows account](https://support.microsoft.com/en-us/windows/experience/startup-boot/configure-startup-applications-in-windows).
Turn the option off and save to remove that shortcut. If you move or upgrade
cDuck to a different folder, open the new copy and save Settings to update
the shortcut. If Windows has disabled the startup entry, check
**Settings → Apps → Startup** in Windows.

## Use push to talk

1. Under **Triggers**, click **Push to talk** and then **Set key**.
2. Press and release the key you use in Discord. You can include Ctrl, Shift
   or Alt, use a single left or right modifier, or select **Middle mouse**,
   **Mouse 4** or **Mouse 5**. Click **Save**.
3. Hold your key with **Ducking** on. Look for **Held** beside the
   binding. The key works while a game is in focus or cDuck is in the tray.

For push to talk on your side and automatic ducking when others speak,
switch off the **microphone** trigger and leave **Discord** on. Otherwise
your microphone can still trigger ducking even when the key is up.

The key starts the profile's fade down immediately, bypassing microphone
sensitivity and trigger delay. When you release it, the normal hold and fade
back apply once all triggers are quiet. The strongest active reduction wins.

Each profile starts with no key assigned. To remove a binding, choose
**Push to talk → Clear → Save**. **Ctrl+Shift+D** is reserved for turning
ducking on and off. cDuck checks only the configured key and its required
modifiers while ducking is enabled. It leaves the key available to other
apps and does not change your Discord settings or control your microphone.

## Customize it

Use the **Default** menu beside the duck to create, duplicate, rename, switch
or delete profiles. Changes save locally in `%APPDATA%\cDuck\settings.json`.
Each profile has its own triggers, target mode, exclusions and response curve.

- **Triggers** watch every matching session for each executable, including new
  process IDs after a restart. Add a running app or enter its executable name.
  The default microphone follows the Windows communications input. You can
  also pick a specific input. The sliders icon on each row opens detection
  gain, smoothing and a custom reduction for that trigger. Click the trash
  icon to remove it, then **Undo** to put it back before your next edit.
  In **All except triggers**, a removed app can be ducked again. Use its
  switch instead to pause detection and keep it protected.
- **Targets** can have individual minimum and maximum mixer levels while
  ducked. The floor never turns up a quiet app. An optional target threshold
  delays the change until that app makes sound above the chosen level.
- **Ducking response** controls how far and how quickly levels move. Choose
  **Advanced** for a smooth, linear or fast fade and a trigger delay that
  helps filter out brief sounds.

## Build from source

Use Windows with [stable Rust](https://rust-lang.org/tools/install/) and the
[C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
with the **Desktop development with C++** workload. Open the project folder in
VS Code, choose **Terminal → New Terminal**, and run

```powershell
cargo run
```

Cargo downloads dependencies on the first build. The release executable embeds
the window, artwork and tray icon. The other files in the build folder can stay
on the development PC.

| Command | Result |
| --- | --- |
| `cargo run` | Open the desktop window |
| `cargo run -- --once` | One text snapshot, then exit |
| `cargo run -- --watch` | Continuous output even when using a pipe |
| `cargo run -- --settings` | Create a settings file if needed and print its location |
| `cargo run -- --duck` | Start ducking in an interactive terminal. Press Q to restore and exit |
| `cargo build --release` | Build `target\release\cDuck.exe` for Windows |
| `.\tools\package.ps1` | Build an x64 ZIP in `target` with the Visual C++ runtime linked into the app |

For the interactive console, press **Q** or **Esc** to exit and use the
**Up** and **Down** arrows to scroll. Quit the desktop app before using
`--duck`. Only one controller runs per Windows session.

## Saved triggers

The default profile watches every Discord.exe session and the Windows default
communications microphone. The status shows which sources cross their thresholds.
For manual configuration, quit cDuck, use `--settings`
to create the file, edit it, then restart cDuck. Use the IDs printed by
`--once` for other apps or a particular microphone. `input:default` follows the
current communications device. The default trigger requires about 40 ms above
−38 dBFS, with 30 ms smoothing and no extra gain.

## Ducking

New profiles reduce other apps by 80% over 100 ms, wait for half a second
of quiet and restore each app over 750 ms. Existing profiles keep their saved
reduction. You can set a separate reduction on each trigger. When multiple
triggers are active, cDuck uses the strongest reduction and keeps the audio
lowered until all triggers are quiet.

`mode` can be `all` or `selected`. Trigger apps, exclusions, disabled targets
and unidentified sessions stay untouched in both modes. In `all` mode new
playback sessions are eligible as soon as cDuck discovers them. Only playback
sessions are adjusted. The input and device master volumes stay unchanged.

If you move a mixer slider while ducked, your adjustment wins for that event.
Exit normally to restore your previous levels.

### What if an app closes while ducked?

Windows can [remember a playback session's volume](https://learn.microsoft.com/en-us/windows/win32/coreaudio/audio-sessions)
when an app closes. cDuck saves the original volume and the last level it
set in `volumes.json`. If a game closes at 20% after starting at 100%, cDuck
can recognize that 20% when the game returns. During the same 80% reduction,
the game stays at 20% and returns to 100% when ducking ends. A game that
started at 70% returns to 70%.

cDuck has to be running to apply the recovery. It keeps pending records for
up to seven days, including across cDuck restarts. It looks for the same
Windows session or a single matching replacement with the expected level.
If several sessions could match, cDuck leaves that level alone until it can
identify the match. A different slider value takes priority. Check the
Windows mixer if an app changes audio devices, another program also changes
volumes, or cDuck is forced to exit during a fade.

## Read the meters

The bars show the loudest sampled peak in roughly the last 100 milliseconds.
The desktop scale runs from −80 to 0 dBFS and the console starts at −60.
A value closer to zero means louder audio.
**Silent** means the peak is at or below the display range. **N/A** means the
meter couldn't provide a reading. **Idle** means no session for that app is
currently active. For apps with several sessions the target row shows the
highest active mixer level, falling back to idle sessions when necessary.

Windows may only update a microphone meter while an app is using the input.
If the level never moves, try [direct mic metering](#if-the-microphone-stays-silent).
The read-only `--once` and `--watch` commands always use Windows meters.

## Check a voice call

1. With ducking enabled, play music and join a Discord voice channel.
2. Have someone else speak, then speak yourself. The music should get quieter
   each time. Discord should stay at its original volume.
3. Leave and rejoin the channel, then fully quit Discord and reopen it. Keep
   cDuck running and check that both triggers work without selecting them again.
4. Open another playback app mid-call in **All except triggers** mode. Check
   that it ducks too. Pause ducking and check the original volumes return.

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
| `src/desktop.rs` | Hosts the embedded window, tray icon and keyboard shortcut. |
| `src/startup.rs` | Manages the optional per-user sign-in shortcut. |
| `src/worker.rs` | Runs the audio engine independently of the window. |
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

Run `cargo test --locked`, `cargo fmt --check` and
`cargo clippy --locked --all-targets -- -D warnings` for the automated checks.
With cDuck closed and a Windows playback device available, run
`cargo test --locked -- --ignored --test-threads=1` for the live Windows tests.
They use private, silent sessions, simulated push-to-talk input and a test
process that reconnects and restarts. The isolation tests use only the
silent test executable and require process loopback support. Check actual
speech, game playback, the key binding and microphone in a Discord call.
