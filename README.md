# cDuck

cDuck lowers games, music and other Windows apps while you or someone in
voice chat is talking. When the conversation stops, each app returns to its
previous volume. You can also use a push-to-talk key or mouse button.

**Windows x64** · [Build from source](https://github.com/joshricker/cDuck/blob/main/DEVELOPMENT.md)

## Get started

1. Build from source or extract a Windows ZIP to a folder you plan to keep.
   Open **cDuck.exe** on the PC where you play games and take calls. The app uses the
   [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).
   The Windows executable is unsigned.
2. Play music or start a game. In **Targets**, choose **All except triggers**
   to lower everything except your voice apps and exclusions. To lower just
   one game, choose **Selected apps** and click **Add target**.
3. Click **Preview for 2s** to hear the effect. The default 80% reduction
   takes an app at 100% volume to 20%, or an app at 80% to 16%. Preview
   works even when ducking is paused.
4. Join a call. Under **Triggers**, watch the Discord and microphone meters.
   Drag each yellow threshold marker above background noise and below normal
   speech. Either trigger can lower the other apps.

**Ducking starts on.** Press **Ctrl+Shift+D** to pause or resume it. Closing
the window sends cDuck to the system tray by default. Click the tray icon to
reopen it. To exit, choose **Quit cDuck** from the tray menu or Settings.

## Updating from an earlier version

1. Choose **Quit cDuck** before replacing the old files. Opening a second
   copy brings the running version back to the front.
2. Extract the new ZIP and run **cDuck.exe**. The title bar shows the
   version. Your profiles and shortcuts stay saved. If you moved cDuck and
   use **Start with Windows**, open Settings and click **Save** to update
   the startup shortcut.
3. Existing Discord triggers keep their previous setting. If game sounds
   move the Discord meter, click the sliders beside **Discord**, enable
   **Isolate app audio** and click **Save**.

## Discord audio isolation

New **Discord.exe** triggers start with **Isolate app audio** on. Look for
**Isolated** below Discord's name during a call. cDuck follows new audio
sessions when you rejoin a call or restart the app. Other applications use
the regular Windows meter unless you enable isolation in their trigger settings.

Isolation helps keep game audio out of the Discord meter. Discord notifications
and streams can still trigger ducking because cDuck responds to sound levels.
If you see **Cannot read**, you can turn isolation off to use the regular meter.

Isolation uses [Windows process loopback](https://learn.microsoft.com/en-us/samples/microsoft/windows-classic-samples/applicationloopbackaudio-sample/)
on Windows 11 or another supported Windows build (20348 or later). cDuck
measures playback from the app and its child processes locally, then discards
the audio. Pausing ducking or disabling the trigger closes its streams.

## If the microphone stays silent

Windows may only update its microphone meter while an app is using the mic.
By default, cDuck reads that meter without opening the microphone.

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
   If **Direct** still shows **Silent**, check the same input in Windows
   **Settings → System → Sound → Input**.

Direct metering starts off on new microphone triggers. It opens the chosen
mic in shared mode, measures the peak across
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

## Profiles, triggers and targets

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

## Volume and timing

New profiles reduce other apps by 80% over 100 ms, wait for half a second
of quiet and restore each app over 750 ms. Existing profiles keep their saved
reduction. You can set a separate reduction on each trigger. When multiple
triggers are active, cDuck uses the strongest reduction and keeps the audio
lowered until all triggers are quiet.

Trigger apps, exclusions, disabled targets and unidentified sessions keep
their volume in both target modes. In **All except triggers**, cDuck picks up
new playback apps automatically. The microphone and device master volumes
stay unchanged.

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
The scale runs from −80 to 0 dBFS. A value closer to zero means louder audio.
**Silent** means the peak is at or below the display range. **N/A** means the
meter couldn't provide a reading. **Idle** means no session for that app is
currently active. For apps with several sessions the target row shows the
highest active mixer level, falling back to idle sessions when necessary.

## Help and source code

[Report a problem](https://github.com/joshricker/cDuck/issues) with the cDuck
version, Windows version and the apps involved. The ZIP includes
`ThirdPartyNotices.txt` for the bundled dependencies. For build instructions
and command-line options, see the
[developer guide](https://github.com/joshricker/cDuck/blob/main/DEVELOPMENT.md).

## License

Copyright © 2026 codec

You may use, modify and redistribute cDuck under the GNU General Public
License, version 3 only (`GPL-3.0-only`). cDuck comes without warranty.
See [LICENSE](LICENSE) for the full terms. A narrow
[additional permission under section 7](WEBVIEW2-EXCEPTION.txt) lets you
distribute cDuck with Microsoft's WebView2 Loader and use the installed
WebView2 Runtime. Third-party components retain their own licenses.

When distributing a Windows build, offer its matching
`cDuck-v<version>-source.zip` alongside the Windows ZIP. The source
archive includes cDuck, build instructions and Windows dependency archives.
