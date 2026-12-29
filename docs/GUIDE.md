# cDuck user guide

A **trigger** tells cDuck when to turn the volume down. A **target** is an
app that gets quieter. For example, make Discord and your mic the triggers
and a game the target. Either side of the conversation will lower the game.

[First call](#get-started) · [Discord](#discord-audio-isolation) ·
[Microphone](#if-the-microphone-stays-silent) · [Push to talk](#use-push-to-talk) ·
[Settings](#settings) · [Shortcut and sounds](#ducking-shortcut-and-sounds) · [Profiles](#profiles-triggers-and-targets) · [Volume](#volume-and-timing) ·
[Recovery](#volume-recovery) · [Output devices](#output-devices) · [Window and tray](#window-and-tray) ·
[Diagnostics](#live-diagnostics) · [Startup](#start-with-windows) · [Updates](#updates) ·
[Privacy](#privacy-and-local-data)

## Get started

Screenshots show v0.9.5 with sample apps and devices. Features marked
v0.9.6 and v0.9.8 are in development. If you're coming
from v0.7.x, [update manually](#updating-from-an-earlier-version) this time.

Starting in v0.9.0, quick setup lets you choose Discord and
microphone triggers, set a reduction and decide whether to lower all other
apps. Choose **Use defaults** to skip it. If you already have a settings
file, cDuck opens your saved profile directly.

1. Download the ZIP ending in **-windows-x64.zip** from the
   [latest release](https://github.com/joshricker/cDuck/releases/latest).
   Extract it to a folder you plan to keep. Open **cDuck.exe**
   on the PC where you play games and take calls. The executable is unsigned
   and uses the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).
2. Play music or start a game. In **Targets**, choose **All except triggers**
   to lower everything except your voice apps and exclusions. To lower just
   one game, choose **Selected apps** and click **Add target**.
3. Click **Preview for 2s** to hear the effect. The default 80% reduction
   takes an app at 100% volume to 20%, or an app at 80% to 16%. Preview
   works even when ducking is paused.
4. Join a call. Under **Triggers**, watch the Discord and microphone meters.
   Drag each threshold marker above background noise and below normal
   speech. Either trigger can lower the other apps.

**Ducking starts on.** The default shortcut to pause or resume is **Ctrl+Shift+D**. Closing
the window sends cDuck to the system tray by default. Click the tray icon to
reopen it. To exit, choose **Quit cDuck** from the tray menu or Settings.

## Window and tray

In v0.9.0, click **Compact window** beside the gear to keep just the trigger
meters and ducking controls in view. Use **Expand window** to bring the
targets and timing controls back. The compact layout lasts until you expand
or quit. For lighter colors, turn on **Light theme** in Settings and save.

<img src="images/compact.png" width="430" alt="Compact window in the light theme with Discord and microphone meters">

Right-click the tray icon and open **Profiles** to switch without bringing
up the window. A check mark identifies the current profile. The regular
duck means listening, a green down arrow indicates ducking or a preview,
and a grey duck with pause bars means ducking is off. Hover for the status
and profile name. In v0.9.8, the tooltip also shows the current reduction
and the trigger or phase, such as **Push to talk**, **Hold** or **Fade back**.

In v0.9.8, you can turn on **Settings → Show on-screen ducking indicator**.
Try **Preview for 2s** after saving. A small panel appears near the bottom
right of the active display, even when cDuck is in the tray. It lets
clicks through and disappears when the volume returns. The panel may be
visible in screen shares and may be hidden by exclusive full-screen games.
Leave it off (the default) to keep trigger names off your desktop.

When ducking starts, the duck in the window briefly dips. It stays still
when reduced motion is enabled. cDuck uses icons from running apps when
available and built-in symbols for apps without an accessible icon.

Starting in v0.9.6, **Start minimized** runs the audio controller without
opening WebView2. The tray menu and hotkeys remain available. After you
send the window to the tray, cDuck waits 10 seconds before releasing the
interface. It keeps an open dialog or pending Undo in memory. Opening the
window again can take a moment.

## Read the meters

If the room noise reaches −50 dB and your voice reaches −25 dB, try a
threshold of −38 dB. Drag the yellow marker right if background noise
triggers ducking, or left if cDuck misses the start of a sentence.

The bars show the loudest sampled peak in roughly the last 100 milliseconds.
The scale runs from −80 to 0 dBFS. A value closer to zero means louder audio.
**Silent** means the peak is at or below the display range. **N/A** means the
meter couldn't provide a reading. **Idle** means no session for that app is
currently active. For apps with several sessions the target row shows the
highest active mixer level, falling back to idle sessions when necessary.

## Discord audio isolation

New **Discord.exe** triggers start with **Isolate app audio** on. Look for
**Isolated** below Discord's name during a call. cDuck follows new audio
sessions when you rejoin a call or restart the app. Other applications use
the regular Windows meter unless you enable isolation in their trigger settings.

If the Discord meter moves in time with your game while the call is quiet,
click the sliders beside **Discord**, turn on **Isolate app audio** and
click **Save**. Older profiles may still have this switched off.

<details>
<summary>Show the Discord trigger settings</summary>

<img src="images/isolation.png" width="620" alt="Discord trigger with Isolate app audio enabled and the threshold set to −38 dB">

</details>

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

<details>
<summary>Show the microphone settings</summary>

<img src="images/mic.png" width="620" alt="Microphone trigger with Direct mic metering enabled for a sample USB headset">

</details>

Direct metering is off by default. It opens the chosen mic in shared mode,
measures the peak across all channels locally and discards each audio packet.
cDuck never saves or transmits the audio. Windows may show a microphone
indicator. The mic can trigger ducking even if you mute yourself in Discord.
Pausing ducking, disabling the mic trigger or quitting cDuck stops direct
metering for that trigger. Closing to the tray keeps it running.

## Use push to talk

1. Under **Triggers**, click **Push to talk** and then **Set key**.
2. Press and release the key you use in Discord. You can include Ctrl, Shift
   or Alt, use a single left or right modifier, or select **Middle mouse**,
   **Mouse 4** or **Mouse 5**. Click **Save**.
3. Hold your key with **Ducking** on. Look for **Held** beside the
   binding. The key works while a game is in focus or cDuck is in the tray.

<details>
<summary>Show the push-to-talk settings</summary>

<img src="images/push.png" width="620" alt="Push to talk with Mouse 4 selected">

</details>

For push to talk on your side and automatic ducking when others speak,
switch off the **microphone** trigger and leave **Discord** on. Otherwise
your microphone can still trigger ducking even when the key is up.

The key starts the profile's fade down immediately, bypassing microphone
sensitivity and trigger delay. When you release it, the normal hold and fade
back apply once all triggers are quiet. The strongest active reduction wins.

Each profile starts with no key assigned. To remove a binding, choose
**Push to talk → Clear → Save**. Choose a different key from the enabled
ducking shortcut. cDuck checks only the configured key and its required
modifiers while ducking is enabled. It leaves the key available to other
apps and does not change your Discord settings or control your microphone.

## Settings

Click the gear in the main window. In v0.9.5 the wider **Settings**
window puts startup, tray and theme options on the left and the shortcut
and sound previews on the right. **Software updates** and **Output
devices** span the full width below them. These settings apply across
profiles. Click **Save** to apply changes or **Cancel** to discard them.

In v0.9.8, **Accent color** offers Gold (the default), Mint, Blue, Violet
and Rose. Try them with either theme. The window previews your changes
immediately. **Cancel** also restores the previous colors.

![Settings in the light theme with Ctrl+Shift+D, Glass sound previews and the update mode visible](images/settings.png)

## Ducking shortcut and sounds

Starting in v0.9.1, open **Settings → Toggle ducking shortcut → Change key**.
Press and release a combination such as **Ctrl+Alt+D**, or a function key
such as **F9**, then click **Save**. **Esc** cancels key assignment.
**Reset** selects **Ctrl+Shift+D** again. If the shortcut is off, you
can still see your saved key and sound. Turn it on to edit them.

The shortcut works across profiles, including while cDuck is in the tray.
Windows reserves F12. If Windows rejects a new shortcut or a profile uses
it for push to talk, choose a different one. Your previous setting stays
in place. When importing a profile with a conflicting push-to-talk key,
change or disable the ducking shortcut first.

**Shortcut sounds** starts on. In v0.9.2, open **Settings → Toggle ducking
shortcut → Sound style** to choose a pair. **Glass** is the default, with a
clear ping and a short ringing tail. Try **Spark** for brighter chirps,
**Switch** for crisp clicks, **Drop** for rounded pops or **Original** for
the v0.9.1 sounds.

Use the play buttons to hear both cues without changing your mix, even
when shortcut sounds are muted. Click **Save** to use that style across
all profiles. **Cancel** keeps the previous style.

- **On** plays one rising sound. Your triggers can lower other apps again.
- **Off** plays two lower, falling sounds. Ducking is paused.

Voice activity, push to talk and clicking the window or tray switch stay
silent. To keep the keyboard shortcut without the sounds, switch off
**Shortcut sounds** and click **Save**.

## Output devices

Starting in v0.9.3, cDuck can follow the **default Windows playback
device**. Automatic switching is off by default, including after upgrades.

1. Open **Settings → Output devices** and turn on **Automatic switching**.
2. Set your speakers to **Pause ducking**.
3. Set your headset to **Enable ducking** to keep your current profile,
   or choose **Enable with Gaming** if you have a profile named Gaming.
4. Click **Save**. Switch the default output in Windows to try both rules.

If the names are confusing, v0.9.4 adds **Assign speakers and headset**.
This step is optional. You can leave working rules as they are.

1. Open **Assign speakers and headset** with **Automatic switching** on.
2. Select your speakers as the Windows output. When cDuck shows the new
   default, click **Use current** next to **Speakers**. Repeat for **Headset**.
   You can also choose each device from its list.
3. Check the actions beside the lists and click **Save**. New rules pause
   ducking on speakers and enable it on the headset. First-time assignments
   keep any actions you already set for those devices.

![Output devices with Desktop Speakers set to pause ducking and USB Headset set to enable the Gaming profile](images/outputs.png)

**Swap devices** exchanges the two assignments. Actions and profiles move
with their roles. Choosing **Not assigned** removes that role's rule.
Windows can call both outputs “Headset” and cDuck will still recognize
each by its device ID. If Windows uses one ID for both, cDuck can't detect
the change. Use the ducking toggle or shortcut in that case.

cDuck checks the output about once a second, even in the tray. It also
applies the current device's rule at launch, when you enable switching or
when you change that rule. A manual change stays in effect until the next
matching switch. **Leave unchanged** keeps the current profile and ducking
state. Changing only Discord's output or the default communications device
doesn't trigger a switch.

Connect an output once to set it up. Saved devices remain listed as
**Offline** when disconnected. The rules stay on this PC and are excluded
from profile exports. Renaming a profile keeps its rules. Deleting it
removes rules linked to it.

To stop automatic changes, turn off **Automatic switching** and save.
Your current ducking state, profile and saved device choices stay intact.

## Profiles, triggers and targets

Open the profile menu beside the duck (initially **Default**) to create,
duplicate, rename, switch or delete profiles. cDuck saves changes locally in
`%APPDATA%\cDuck\settings.json`.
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

## Transfer a profile

Starting in v0.9.0, select the profile you want to share and open the
profile menu again. Choose **Export active → Save file**. The JSON file
contains that profile's rules, timing, app names, specific microphone
names and identifiers, and any push-to-talk binding. Review these details
before sharing. Your desktop preferences and volume history stay local.

On the other PC, choose **Import profile**, select the JSON file and
review the preview. Choose **Add profile** to keep it. The active profile
doesn't change. A duplicate gets a numbered name, such as **Gaming (2)**.
Select the new profile to use it. If a saved microphone is offline,
select the input you use on this PC. Direct mic metering can open the
mic as soon as you activate the profile.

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
identify the match. A different slider value takes priority.

Starting in v0.9.6, cDuck records each planned volume change before applying
it. If cDuck or Windows stops mid-fade, reopen cDuck and play audio from the
affected app. Check **Targets → Volume recovery**. If you moved a slider
or changed outputs, check the level in Windows Volume mixer too. Recovery
depends on Windows returning a matching session and an intact recovery file.

## Volume recovery

In v0.9.0, open **Targets → Volume recovery**. The count includes sessions
being ducked now and sessions waiting to come back. Check the app, output
and original volume before choosing **Restore**. That session returns to
its original volume immediately and stays there for the rest of this duck.
Other sessions keep their own settings. The next conversation can lower
the restored app again.

![Volume recovery showing current and original levels for three running apps and one offline app](images/recovery.png)

If **Restore** is disabled, the app may be offline, several sessions may
match, or Windows may not be able to read the slider. cDuck checks again
as sessions return. If you change a mixer slider yourself, your adjustment
takes priority.

## Live diagnostics

In v0.8.0 or later, click **Diagnostics** in the top bar. The banner shows
what's lowering your volume and by how much. Try **Clear history**, play a
game during a quiet call, then have a friend speak. Watch which trigger fires.

![Live diagnostics showing the microphone falling quiet, then Discord crossing its threshold and triggering an 80% reduction](images/diagnostics.png)

| Tab | What to look for |
| --- | --- |
| Activity | Read from the top for the latest trigger, push-to-talk, fade and device events. |
| Triggers | Compare the level after smoothing and detection gain with the threshold. Check whether Discord uses isolation and whether the mic is muted. |
| Sessions | See each playback session separately, including the output device, its role in ducking and its original and current volumes. A game at 60% should read 12% during a full 80% reduction. |
| Devices | Check which microphones and outputs Windows reports after you unplug or switch headsets. |

The last 100 events stay in memory, including while cDuck is in the tray.
**Clear history** removes them. Quitting cDuck clears them too.
**Export report** opens a Windows save dialog. The text file contains meter
readings, settings such as thresholds, session roles and relative event times.
It omits app, profile and device names, paths, device IDs, key bindings,
wall-clock times and audio. Review the file before sharing it. Screenshots
of the live view can show names that the report omits.

## Start with Windows

1. Open **cDuck.exe** from the folder where you plan to keep it.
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

## Updates

Starting with v0.8.0, the desktop app checks GitHub for a newer stable release
about 15 seconds after launch and every 24 hours while running. Open
**Settings → Software updates** to change the behavior for all profiles.
Keep **Check automatically** for notifications, choose **Check and download**
to prepare verified updates in the background, or choose **Manual only**
to stop automatic checks. Click **Save**.

1. Open **Updates** in the bottom bar or tray menu. Choose **Check now**
   for a manual check. A new version appears in the menu when available.
2. Choose **Download update** if needed. cDuck checks the size and SHA-256 checksum
   against GitHub's release information. Windows builds are unsigned.
3. When you're ready to interrupt ducking, choose **Install and restart**.
   cDuck restores volumes on exit and keeps your settings and profiles.
   You can close the dialog and continue using cDuck. Quitting before
   installation discards the download.

The updater replaces only **cDuck.exe** in its current folder. It keeps
the previous version beside it as `cDuck-v<version>.exe.bak`. To roll back,
quit cDuck, move the new executable aside and rename the backup to **cDuck.exe**.
If that backup name already exists, move the older backup to another folder
before trying again. For a renamed executable, a read-only folder or a fresh
copy of the bundled documentation and notices, use the full ZIP.

## Updating from an earlier version

Use these steps for v0.7.x or any manual update.

1. Choose **Quit cDuck** before replacing the old files. Opening a second
   copy brings the running version back to the front.
2. Build or extract the new version and run **cDuck.exe**. The title bar shows the
   version. Your profiles and shortcuts stay saved. If you moved cDuck and
   use **Start with Windows**, open Settings and click **Save** to update
   the startup shortcut.
3. Existing Discord triggers keep their previous setting. If game sounds
   move the Discord meter, click the sliders beside **Discord**, enable
   **Isolate app audio** and click **Save**.

## Privacy and local data

cDuck checks audio levels on your PC. Isolated app audio and direct mic
metering read samples in memory and discard them after measuring the level.
cDuck doesn't save or upload audio. **Direct mic metering** can keep the
mic open outside calls, even with Discord muted. Disable the trigger or
quit cDuck to stop it.

Update checks and downloads contact GitHub, which sees your IP address and
the cDuck request. cDuck sends no audio, diagnostic reports, app lists,
profiles or keyboard bindings with these requests. It never uploads reports.
See [Updates](#updates) to disable automatic checks. Console commands don't
check for updates.

By default cDuck stores its data in `%APPDATA%\cDuck`.

| Item | What it contains |
| --- | --- |
| `settings.json` | Profiles, selected apps and devices, output rules with device names and IDs, keyboard or mouse bindings and preferences. |
| `volumes.json` | Windows audio session identifiers, app names, volume levels and timestamps for pending restores. These identifiers may contain local paths. |
| `WebView2` | The local browser profile used to display the desktop window. |

App icons are read locally from Windows executables and cached in memory.
In v0.9.8, cDuck can also read the icon from a local Discord, PTB or
Canary installation when a running app icon is unavailable. It uses a
built-in symbol if neither source works. Exported profiles are separate
files in the location you choose.
Keep settings and volume history private. To remove cDuck, disable **Start with Windows**,
save and choose **Quit cDuck** to restore volumes. You can then delete
the files you extracted and, if you want to discard your profiles and any pending
volume restores, its data folder.

## Troubleshooting

| Symptom | What to try |
| --- | --- |
| No sound after sleep, hibernation or unplugging a headset | Check the default Windows output and play audio. Open **Diagnostics → Devices** to see whether Windows has made the device available again. Check **Settings → Output devices** if your profile changed. |
| The Discord or mic meter is stuck | Check **Diagnostics → Triggers**. Rejoin the call or [check the selected mic](#if-the-microphone-stays-silent). |
| Volume recovery is unavailable | Check free space and write access to the [data folder](#privacy-and-local-data). Quit cDuck and back up `volumes.json` before repairing it. Check any affected sliders in Windows Volume mixer. |
| Settings cannot be read | With cDuck closed, back up `settings.json`. Rename it to start fresh, or restore a working copy to keep your profiles. |
| Another copy controls audio | Quit the tray copy or press **Q** in a running `--duck` console. Only one controller can change volumes at a time. |

## Help and source code

[Report a bug](https://github.com/joshricker/cDuck/issues/new?template=bug-report.yml)
with the cDuck version, Windows version and apps involved. Leave out personal
details, private chat, device IDs and full settings files.

See the [developer guide](../DEVELOPMENT.md) for build instructions and
command-line options, or the [changelog](../CHANGELOG.md) for version history.
The Windows ZIP includes `ThirdPartyNotices.txt` for bundled dependencies
and `COPYRIGHT-library.html` for the Rust standard library.

## License

Copyright © 2026 Codec

You may use, modify and redistribute cDuck under the GNU General Public
License, version 3 only (`GPL-3.0-only`). cDuck comes without warranty.
See [LICENSE](../LICENSE) for the full terms. A narrow
[additional permission under section 7](../WEBVIEW2-EXCEPTION.txt) lets you
distribute cDuck with Microsoft's WebView2 Loader and use the installed
WebView2 Runtime. Third-party components retain their own licenses.

When distributing a Windows build, offer its matching
`cDuck-v<version>-source.zip` alongside the Windows ZIP. The source
archive includes cDuck, build instructions and Windows dependency archives.
