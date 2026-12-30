# cDuck user guide

cDuck lowers the volume of games and music during a conversation and
brings each app back to its own level afterward. A **trigger** tells
cDuck when to lower the volume. A **target** is an app that gets quieter.
With Discord and your microphone as triggers and a game as the target,
either side of the conversation can lower the game.

| I want to… | Go to |
| --- | --- |
| Set up a call | [Get started](#get-started) · [Meters](#read-the-meters) · [Discord](#discord-audio-isolation) · [Microphone](#if-the-microphone-stays-silent) · [Push to talk](#use-push-to-talk) |
| Tune my mix | [Profiles and apps](#profiles-triggers-and-targets) · [Timing](#volume-and-timing) · [Output devices](#output-devices) · [Profile sharing](#transfer-a-profile) |
| Customize cDuck | [Window and tray](#window-and-tray) · [Indicator](#customize-the-indicator) · [Settings](#settings) · [Shortcut and sounds](#ducking-shortcut-and-sounds) · [Startup](#start-with-windows) |
| Check a problem | [Diagnostics](#live-diagnostics) · [Recovery](#volume-recovery) · [Troubleshooting](#troubleshooting) |
| Manage my copy | [About cDuck](#about-cduck) · [Updates](#updates) · [Manual upgrade](#updating-from-an-earlier-version) · [Restore settings](#restore-settings-after-an-upgrade) · [Privacy and local data](#privacy-and-local-data) |

## Get started

cDuck runs as a standalone Windows x64 executable. It uses the
[WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).
This guide covers **cDuck v0.10.0**. Screenshots use sample apps and
devices. If you're upgrading, see [Updating from an earlier version](#updating-from-an-earlier-version).

1. Download the ZIP ending in **-windows-x64.zip** from the
   [latest release](https://github.com/joshricker/cDuck/releases/latest).
   Extract it to a folder you plan to keep and open **cDuck.exe** on the
   PC where you take calls. The executable is unsigned.
2. In **Quick setup**, choose **Use defaults** for Discord and your Windows
   communications mic, or **Next** to adjust the mix. If you already
   have a settings file, cDuck opens your saved profile.
3. Play music or start a game. **All except triggers** lowers other apps
   automatically, respecting your exclusions. To lower just one game,
   choose **Selected apps → Add target** and pick the game.
4. Click **Preview for 2s** to hear the effect. The default 80% reduction
   takes an app at 100% volume to 20%, or an app at 80% to 16%. Preview
   works even when ducking is paused.
5. Join a call. Under **Triggers**, watch the Discord and microphone meters.
   Drag each threshold marker above background noise and below normal
   speech. Either trigger can lower the other apps.

**Ducking starts on** unless an [output device rule](#output-devices)
pauses it. Press **Ctrl+Shift+D** to pause or resume. A manual pause
lasts until you resume, a device rule enables ducking or you restart
cDuck. If you use a [push-to-talk key](#use-push-to-talk), you can match
that key in cDuck and switch off the mic trigger.

## Window and tray

Click **Compact window** beside the gear to keep the trigger meters and
ducking controls in view. **Expand window** brings back the targets and
timing controls. The full window can shrink to 640×480 and compact mode to
350×240. cDuck adjusts the window to the current display when you open or
expand it or change display scaling.

<img src="images/compact.png" width="430" alt="Compact light window with the Blue accent, Discord above its threshold and the microphone below it">

**Send to tray** hides the window while ducking keeps working. Closing
the window does the same by default. Click the tray icon to reopen it.
Right-click to pause or enable ducking, switch **Profiles**, check for
updates or **Quit cDuck**. A check mark identifies the current profile.

| Tray icon | What it means |
| --- | --- |
| Regular duck | Listening for triggers |
| Green down arrow | Ducking or running a preview |
| Grey duck with pause bars | Ducking is off |

Hover over the icon to see the active profile and status. While ducking,
the tooltip also shows the current reduction and the trigger or phase,
such as **Push to talk**, **Hold** or **Fade back**.

For a visible cue while you play, turn on **Settings → Show on-screen
ducking indicator**, click **Save** and try **Preview for 2s**.

<img src="images/indicator.png" width="256" alt="On-screen indicator showing Discord triggering an 80% reduction">

The indicator shows the trigger and current reduction near the bottom
right of the active display, even when cDuck is in the tray. Clicks pass
through to the app beneath it.
The panel disappears when the fade ends. It can show trigger names in a
screen share, and some exclusive full-screen games can hide it.
The indicator is off by default.

When ducking starts, the duck in the window briefly dips. It stays still
when reduced motion is enabled. cDuck uses icons from running apps when
available and built-in symbols for apps without an accessible icon.

To save memory, **Start minimized** leaves the window unloaded until you
open it. After 10 seconds in the tray, cDuck can unload the window again
if no dialog or **Undo** is open. Reopening it can take a moment.
The tray controls, shortcuts and audio rules stay active throughout.

### Customize the indicator

Open **Settings → On-screen indicator → Customize**. For a small cue
that leaves your game visible, choose **Icon only**, set **Size** to
**55%** and slide **Background opacity** to **0%**. Turn on **Enabled**
and click **Save**.

![Indicator editor previewing Ducking off after an output switch, with event choices, appearance and position](images/indicator-settings.png)

Choose when the indicator appears. **Enabled** controls all three events.
They start selected, and you can turn off any combination except the last
one. To see just the confirmations, clear **While ducking**.

| Event | What appears |
| --- | --- |
| **While ducking** | The live reduction and the trigger or phase, until the volume returns. |
| **Hotkey** | A confirmation when the shortcut turns ducking on or off, even with shortcut sounds muted. |
| **Output switch** | A confirmation when a playback device rule turns ducking on or off. A profile change alone stays quiet. |

Green **Ducking on** means your triggers can lower the volume. Amber
**Ducking off** means they're paused. The message always includes the
state, even with an icon-only layout. **Source** adds the reason, either
**Hotkey** or **Output switch**. The confirmation briefly replaces the
live indicator and works while cDuck is in the tray. **On/off duration**
sets how long both types of confirmation stay visible, from 0.5 to 10
seconds. The default is 2 seconds.

- **What appears.** Start with a preset or pick any combination of the
  duck icon, “Ducking” label, source, reduction percentage and level bar.
  **Compact** keeps just the duck and percentage. Hide **Source** if you
  share your screen. The percentage shows how much cDuck is reducing the
  volume, so an 80% reduction leaves 20% of the original level.
- **Appearance.** Adjust the size from 50% to 160%. **Overall opacity**
  affects everything, including the text. **Background opacity** affects
  just the panel behind it.
- **Position.** Drag the sample in the picture or click one of the nine
  dots. Fine-tune with **Horizontal**, **Vertical** and **Edge spacing**.
  **Active display** follows the foreground app. Choose **Primary display**
  to keep the indicator on your main screen.
- **Try it.** Choose a **Sample** and click **Preview on screen**. The
  Discord example lasts five seconds. The on/off examples use your
  selected duration. Previews work even with **Enabled** off and leave
  your audio and ducking state alone. Adjust a control to update the
  preview or click **Stop preview**.

**Back to settings** keeps your edits until you save or cancel. **Reset
to defaults** restores the full layout at 80% size, 90% overall opacity
and 65% background opacity in the bottom right. It selects all three
events, restores the two-second duration and leaves **Enabled** alone.
These settings apply to all profiles.

## Read the meters

If the room noise reaches −50 dB and your voice reaches −25 dB, try a
threshold of −38 dB. Drag the threshold marker right if background noise
triggers ducking, or left if cDuck misses the start of a sentence.

The bars show the loudest sampled peak in roughly the last 100 milliseconds.
The scale runs from −80 to 0 dBFS. A value closer to zero means louder audio.
The trigger meter includes **Detection gain**. To see the level after
**Smoothing**, open **Diagnostics → Triggers**.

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

1. Under **Triggers**, click **Push to talk**.
2. For a keyboard binding, click **Set key** or **Change key** and press
   and release the key you use in Discord. You can include Ctrl, Shift or
   Alt. A single left or right modifier also works. For a mouse binding, select
   **Middle mouse**, **Mouse 4** or **Mouse 5**. Click **Save**.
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

Click the gear in the main window. These settings apply across profiles.
On a small display, scroll within **Settings** to find all the controls.

- **Window and startup** controls sign-in, tray behavior, the on-screen
  indicator and colors. **Close to system tray** is on by default.
  Enable **Minimize to system tray** to hide the taskbar button when you
  minimize cDuck.
- **Light theme** and **Accent color** preview changes immediately.
  Try Gold (the default), Mint, Blue, Violet or Rose with either theme.
- **Toggle ducking shortcut** lets you change the global key and try the
  [shortcut sounds](#ducking-shortcut-and-sounds).
- **Software updates** controls [automatic checks and downloads](#updates).
  Expand **Output devices** to [set rules for your speakers and headset](#output-devices).
- [**About cDuck**](#about-cduck) shows the version, release notes and licenses.

Click **Save** to apply your choices. **Cancel** discards changes and
restores the previous colors.

![Settings with the Violet accent, on-screen indicator enabled, Ctrl+Shift+D shortcut and Glass sound previews](images/settings.png)

## Ducking shortcut and sounds

The global shortcut pauses or resumes automatic ducking with one press.
[Push to talk](#use-push-to-talk) lowers the volume while you hold a key.
To change the global shortcut, open
**Settings → Toggle ducking shortcut → Change key**.
Press and release a combination such as **Ctrl+Alt+D**, or a function key
such as **F9**, then click **Save**. **Esc** cancels key assignment.
**Reset** selects **Ctrl+Shift+D** again. If the shortcut is off, you
can still see your saved key and sound. Turn it on to edit them.

The shortcut works across profiles, including while cDuck is in the tray.
Windows reserves F12. If Windows rejects a new shortcut or a profile uses
it for push to talk, choose a different one. Your previous setting stays
in place. When importing a profile with a conflicting push-to-talk key,
change or disable the ducking shortcut first.

**Shortcut sounds** starts on. Open **Settings → Toggle ducking
shortcut → Sound style** to choose a pair. **Glass** is the default, with a
clear ping and a short ringing tail. Try **Spark** for brighter chirps,
**Switch** for crisp clicks, **Drop** for rounded pops or **Original** for
the first cDuck sounds.

Set **Sound volume** from 0% to 100% (default 100%). This changes both
shortcut sounds and their previews without changing how much cDuck
lowers your games. At 0%, previews are silent too.

Click **On** or **Off** to preview a sound. Click the same button again
to stop it. You can preview sounds even with **Shortcut sounds** switched
off. Click **Save** to apply the style and volume to all profiles.

- **On** lets your triggers lower other apps again. The built-in styles
  play one rising sound.
- **Off** pauses ducking. The built-in styles play two lower, falling sounds.

Voice activity, push to talk and clicking the window or tray switch stay
silent. To keep the keyboard shortcut without the sounds, switch off
**Shortcut sounds** and click **Save**.

### Custom shortcut sounds

Choose different sounds so you can tell which way you toggled ducking
without looking at the screen.

1. Open **Settings** and enable **Toggle ducking shortcut** and **Shortcut
   sounds**. Set **Sound style** to **Custom**.
2. Click **Choose…** beside **On** or **Off**. Select a local WAV, MP3 or
   OGG (Vorbis or Opus) file. Use mono or stereo clips up to 10 seconds
   and 10 MB each. You can mix file formats.
3. Click the **On** and **Off** play buttons to check the sounds. **Replace…**
   changes one file. The **×** beside a file resets that sound to Glass.
4. Click **Save**. The pair applies to the toggle shortcut across all profiles.

![Settings showing separate On and Off previews with Sunrise.wav and Nightfall.ogg selected](images/custom-sounds.png)

Keep your files in place. cDuck remembers their locations and loads the
sounds into memory. Switching to a built-in style keeps your choices.

If a file goes missing or becomes unreadable, Settings shows a warning
beside its name. A sound already in memory may still work until you quit.
If cDuck can't load the file, the shortcut uses Glass for that sound.
Choose **Replace…** to reload it or **×** to keep Glass.

## Output devices

cDuck can follow the **default Windows playback device**. Automatic
switching is off by default. If you've already set up rules, updating
cDuck keeps your choices.

1. Open **Settings → Output devices** and turn on **Automatic switching**.
2. Set your speakers to **Pause ducking**.
3. Set your headset to **Enable ducking** to keep your current profile,
   or choose **Enable with Gaming** if you have a profile named Gaming.
4. Click **Save**. Switch the default output in Windows to try both rules.

If Windows labels your speakers as a headset or gives both devices the
same name, you can assign the two outputs yourself. This is optional.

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
  ducked. The minimum never turns up a quiet app. In a target's settings,
  move **Only duck above** to the right to wait for that app to make sound
  above the chosen level. Move it all the way left to disable the threshold.
  Use **Add to exclusions** to protect an app in both target modes.
- **Ducking response** controls how far and how quickly levels move. Choose
  **Advanced** for a smooth, linear or fast fade and a trigger delay that
  helps filter out brief sounds.

## Transfer a profile

Select the profile you want to share and open the profile menu again.
Choose **Export active → Save file**. The JSON file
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

Use **Ducking response** to tune a profile. Click **Preview for 2s**
while a target plays audio to try your settings.

| Control | Default | What to adjust |
| --- | --- | --- |
| Reduction | 80% | Lower this if the game gets too quiet. At 80%, a game playing at 60% drops to 12%. |
| Fade down | 100 ms | Shorten this to make room for a voice sooner. |
| Hold | 500 ms | Increase this if the sound comes back between words. |
| Fade back | 750 ms | Increase this for a gentler return to the original volume. |
| Advanced → Trigger delay | 40 ms | Increase this if short clicks start a fade. Push to talk bypasses this delay. |
| Advanced → Fade curve | Smooth | Try Linear or Fast to change how the volume moves through each fade. |

To lower the game by a different amount when you speak, click the sliders
on the mic trigger and turn on **Custom reduction**. When multiple
triggers are active, cDuck uses the strongest reduction. The hold starts
when all triggers are quiet.

Trigger apps, exclusions, disabled targets and unidentified sessions keep
their volume in both target modes. In **All except triggers**, cDuck picks up
new playback apps automatically. The microphone and device master volumes
stay unchanged.

If you move a mixer slider while ducked, cDuck keeps your adjustment for
that event. **Quit cDuck** restores the other affected sessions before exit.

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

cDuck records each planned mixer change before applying it. When Windows
signals sleep or shutdown, cDuck tries to restore active sessions. On
wake it checks for connected devices and apps again.

If cDuck or Windows stops mid-fade, reopen cDuck and play audio from the
affected app. Check **Targets → Volume recovery**. If you moved a slider
or changed outputs, check the level in Windows Volume mixer too. Recovery
depends on Windows returning a matching session and an intact recovery file.

## Volume recovery

Open **Targets → Volume recovery**. The count includes sessions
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

Click **Diagnostics** (the pulse icon) in the top bar. The banner shows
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
   in the system tray. Any rule for the default playback device applies
   at launch.

cDuck adds a shortcut to the
[Startup folder for your Windows account](https://support.microsoft.com/en-us/windows/experience/startup-boot/configure-startup-applications-in-windows).
Turn the option off and save to remove that shortcut. If you move or upgrade
cDuck to a different folder, open the new copy and save Settings to update
the shortcut. If Windows has disabled the startup entry, check
**Settings → Apps → Startup** in Windows.

## About cDuck

Open **Settings → About cDuck** to check your version. **What's new**
opens automatically after an upgrade. If you start minimized, you'll
see it when you open the window. Click **Got it** to dismiss it. You can
read it again here at any time.

![About cDuck with the current version, What's new and Licenses and notices](images/about.png)

Choose **Licenses and notices** to read the GPL, the WebView2 permission
and the notices for third-party components and the Rust standard library.
Both the release notes and the license texts are built into **cDuck.exe**
and work offline. **Source on GitHub** opens the project in your browser.

## Updates

By default, the desktop app checks GitHub for a newer stable release
about 15 seconds after launch and every 24 hours while running. Open
**Settings → Software updates** to change the behavior for all profiles.
Keep **Check automatically** for notifications, choose **Check and download**
to prepare verified updates in the background, or choose **Manual only**
to stop automatic checks. Click **Save**.

1. Open **Updates** in the bottom bar or tray menu. Choose **Check now**
   or **Check again** for a manual check. When an update is available,
   the menu shows its version.
2. Choose **Download update** if needed. cDuck checks the size and SHA-256 checksum
   against GitHub's release information. Windows builds are unsigned.
3. When you're ready to interrupt ducking, choose **Install and restart**.
   cDuck restores volumes on exit and keeps your settings and profiles.
   To keep using cDuck, choose **Later** instead. Quitting before
   installation discards the download.

The updater replaces only **cDuck.exe** in its current folder. It keeps
the previous version beside it as `cDuck-v<version>.exe.bak`. To roll back,
quit cDuck, move the new executable aside and rename the backup to **cDuck.exe**.
If that backup name already exists, move the older backup to another folder
before trying again. For a renamed executable, a read-only folder or a fresh
copy of the bundled guide, use the full ZIP. Your
[settings backup](#restore-settings-after-an-upgrade) is separate from
the executable backup.

## Updating from an earlier version

From v0.8.0 or later, you can [update inside cDuck](#updates). Use the
following steps for v0.7.x or any manual update.

1. Choose **Quit cDuck** before replacing the old files. Opening a second
   copy brings the running version back to the front.
2. Extract the **-windows-x64.zip** from the
   [latest release](https://github.com/joshricker/cDuck/releases/latest)
   and run **cDuck.exe**. The title bar shows the version.
   Your profiles and shortcuts stay saved. If you moved cDuck and
   use **Start with Windows**, open Settings and click **Save** to update
   the startup shortcut.
3. Existing Discord triggers keep their previous setting. If game sounds
   move the Discord meter, click the sliders beside **Discord**, enable
   **Isolate app audio** and click **Save**.

## Restore settings after an upgrade

When you upgrade to v0.10.0, cDuck makes an exact copy of your existing
`settings.json` in `%APPDATA%\cDuck`. This also works on first launch
after a manual ZIP upgrade. The backup is named `settings.before-v0.10.0.json`.
If that name already exists, cDuck reuses an identical copy or keeps
both by adding a number, such as `settings.before-v0.10.0.1.json`.

Restoring a backup brings back **all** profiles and preferences from
that point. Keep a copy of your current settings in case you change your mind.

1. Right-click the tray icon and choose **Quit cDuck**. Closing the
   window normally leaves cDuck running.
2. Paste `%APPDATA%\cDuck` into File Explorer's address bar. Show file
   name extensions and move `settings.json` to a safe, private folder.
3. Select the backup you want. Press **Ctrl+C** and then **Ctrl+V** in
   the same folder. Rename the copy to `settings.json`. Leave the
   original backup, `versions.json` and `volumes.json` in place.
4. Start cDuck and check your profiles, device rules and shortcuts.
   If you want to undo the restore, quit cDuck and put your saved
   `settings.json` back.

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

By default cDuck stores its data in `%APPDATA%\cDuck`. If you've set
`CDUCK_DATA_DIR`, use that folder for settings and backups instead.

| Item | What it contains |
| --- | --- |
| `settings.json` | Profiles, selected apps and devices, output rules with device names and IDs, keyboard or mouse bindings, paths to custom shortcut sounds, preferences and the version that saved them. |
| `settings.before-v<version>.json` and numbered copies | Local [upgrade backups](#restore-settings-after-an-upgrade) with the same private information as the original settings file. Sound files themselves aren't copied. |
| `versions.json` | The upgrade version and whether you've dismissed **What's new**. |
| `volumes.json` | Windows audio session identifiers, app names, volume levels and timestamps for pending restores. These identifiers may contain local paths. |
| `WebView2` | The local browser profile used to display the desktop window. |

App icons are read locally from Windows executables and cached in memory.
cDuck can also read the icon from a local Discord, PTB or Canary
installation when a running app icon is unavailable. It uses a built-in
symbol if neither source works. Exported profiles and diagnostic reports
are separate files in the locations you choose. Neither includes custom
shortcut sounds or their paths.

Keep settings, backups and volume history private. cDuck retains upgrade
backups locally until you remove them. To remove cDuck, disable
**Start with Windows**, save and choose **Quit cDuck** to restore volumes.
You can then delete the files you extracted. Delete the data folder only
if you also want to discard your profiles, backups and pending volume restores.

## Troubleshooting

| Symptom | What to try |
| --- | --- |
| The window won't open | Check the WebView2 Runtime. If cDuck is in the tray, try **Open cDuck** or choose **Quit cDuck** and start it again. |
| No sound change during Preview | Play a target app and check its row in **Targets**. Check the target mode, exclusions and any **Only duck above** setting. |
| The on-screen indicator is missing | Enable it in **Settings**, save and try **Preview for 2s** on the Windows desktop. Check the active display. If it only disappears in a game, try borderless windowed mode. |
| No sound after sleep, hibernation or unplugging a headset | Check the default Windows output and play audio. Open **Diagnostics → Devices** to see whether Windows has made the device available again. Check **Settings → Output devices** if your profile changed. |
| The Discord or mic meter is stuck | Check **Diagnostics → Triggers**. Rejoin the call or [check the selected mic](#if-the-microphone-stays-silent). |
| Volume recovery is unavailable | Check free space and write access to the [data folder](#privacy-and-local-data). Quit cDuck and back up `volumes.json` before repairing it. Check any affected sliders in Windows Volume mixer. |
| Settings cannot be read | Quit cDuck and keep a copy of `settings.json`. Rename it to start fresh, or [restore a backup](#restore-settings-after-an-upgrade) to keep your profiles. |
| cDuck can't back up settings | Check free space and write access to the [data folder](#privacy-and-local-data), then retry the upgrade. |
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
