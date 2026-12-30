<p align="center">
  <img src="docs/images/header.svg" width="100%" alt="cDuck — Audio ducking for Windows">
</p>

<p align="center">
  <a href="https://github.com/joshricker/cDuck/releases/latest"><img src="docs/images/windows.svg" alt="Download for Windows x64"></a>
  <a href="CHANGELOG.md"><img src="docs/images/version.svg" alt="Source version 0.10.0"></a>
  <a href="LICENSE"><img src="docs/images/license.svg" alt="GNU GPL v3 only"></a>
</p>

**cDuck** turns down your games and music when you or a teammate speaks.
Use Discord, your mic or a push-to-talk button as a trigger. When the
conversation pauses, each app fades back to its own volume.

[**Download v0.9.8 for Windows x64 (ZIP)**](https://github.com/joshricker/cDuck/releases/download/v0.9.8/cDuck-v0.9.8-windows-x64.zip) · [User guide](docs/GUIDE.md) · [Changelog](CHANGELOG.md) · [Build from source](DEVELOPMENT.md)

Extract the ZIP and run **cDuck.exe**. No installer is needed. Already
using v0.9.5? Open **Updates** in cDuck to upgrade and keep your profiles.

![Gaming profile with Discord above its threshold, the mic below it and four apps ducked by 80%](docs/images/cduck.png)

*In this example Discord stays at full volume. An 80% reduction takes
Apex Rally from 100% to 20% and Pulse Music from 60% to 12%.*

## In development for v0.10.0

- [Customize the indicator](docs/GUIDE.md#customize-the-indicator). Keep just
  the duck or percentage, change the size and opacity, and put it where
  you want it. Choose how long **Ducking on** or **Ducking off** stays
  visible after a hotkey or output rule changes the state.
- [Choose your own shortcut sounds](docs/GUIDE.md#custom-shortcut-sounds).
  Pick separate WAV, MP3 or Ogg files for on and off, adjust their volume
  and click a preview again to stop it.
- Open [About cDuck](docs/GUIDE.md#about-cduck) for release notes and
  license notices, even offline. Upgrading also saves a
  [local backup of your settings](docs/GUIDE.md#restore-settings-after-an-upgrade).

The public download is still **v0.9.8**.

## New in v0.9.8

<p align="center">
  <img src="docs/images/indicator.png" width="256" alt="On-screen ducking indicator showing Discord and an 80% reduction">
</p>

- **See what triggered ducking.** Hover over the tray icon for the active
  profile, trigger and reduction. For a glance during play, turn on
  **Settings → Show on-screen ducking indicator**. It lets clicks through
  and disappears when the volume returns. It's off by default.
- **Keep cDuck in the tray.** Start minimized to leave the window unloaded
  until you need it. After 10 seconds in the tray, cDuck can unload the
  window while the audio controller keeps working. An open dialog or
  pending Undo keeps the window in memory.
- **Recover after an interruption.** cDuck saves each app's original level
  before lowering it and checks returning apps after a restart. It also
  reconnects to audio devices when Windows wakes up.
- **Make the window yours.** Try five accent colors in either theme.
  App icons are sharper, cDuck can find Discord's local icon between calls,
  and the full window now fits at 640×480.

<details>
<summary>See the Violet accent in Settings and the compact window in Blue</summary>

![Settings with Violet selected, the on-screen indicator enabled and Glass shortcut sounds](docs/images/settings.png)

<p align="center">
  <img src="docs/images/compact.png" width="430" alt="Compact light window with the Blue accent, Mouse 4 for push to talk and two trigger meters">
</p>

</details>

## Your first call

1. Open cDuck on the PC you use for your call. Choose **Use defaults**
   in quick setup to start with Discord and the Windows communications
   microphone. Ducking starts on.
2. Play a game or some music. Leave **All except triggers** selected
   to include new apps automatically. To lower only one game, choose
   **Selected apps → Add target**.
3. Click **Preview for 2s**. Adjust **Reduction**, **Hold** and the
   [fade times](docs/GUIDE.md#volume-and-timing) until it sounds right.
4. Join a call. Drag the marker on each trigger meter above background
   noise and below normal speech. cDuck picks up new Discord sessions
   when you rejoin or restart Discord.

Press <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>D</kbd> to pause or resume.
Closing the window sends cDuck to the tray by default. Choose **Quit cDuck**
to exit.

| During a call | What to do |
| --- | --- |
| Only teammates should trigger ducking | Leave Discord on and switch off the mic trigger. |
| I use push to talk | Match your chat app’s [key or mouse button](docs/GUIDE.md#use-push-to-talk). Switch off the mic trigger to use only the button for your voice. |
| Music should stay at full volume | Add your music player to **Exclusions**. |
| Game audio triggers Discord | Check [Isolate app audio](docs/GUIDE.md#discord-audio-isolation). It's on for new Discord triggers. Notifications and streams can still trigger ducking. |
| My mic stays silent outside calls | Try [Direct mic metering](docs/GUIDE.md#if-the-microphone-stays-silent). This opens the mic while the trigger and ducking are on. cDuck measures the level locally and discards the audio. |

## Switch profiles with your headset

In **Settings → Output devices**, turn on [Automatic switching](docs/GUIDE.md#output-devices).
Choose **Pause ducking** for the speakers and **Enable with Gaming** for
the headset. When you switch the default Windows output, cDuck follows,
even in the tray. If both devices have the same name, use **Assign speakers
and headset → Use current** to identify them one at a time.

<details>
<summary>See the speaker and headset rules</summary>

![Output devices with Desktop Speakers set to pause ducking and USB Headset set to enable the Gaming profile](docs/images/outputs.png)

</details>

Use the profile menu beside the duck to make a copy for another game,
or [transfer a profile](docs/GUIDE.md#transfer-a-profile) to another PC.
Output rules stay on the original PC. You can also switch profiles
from the tray and [customize the shortcut and sounds](docs/GUIDE.md#ducking-shortcut-and-sounds).

## Find out why the volume changed

[**Live diagnostics**](docs/GUIDE.md#live-diagnostics) shows which trigger
fired, when the fade started and how each audio session changed.
[**Volume recovery**](docs/GUIDE.md#volume-recovery) lets you restore a
single app while the others stay quiet. If an app closes while ducked,
cDuck checks its saved level when it returns.

<p align="center">
  <a href="docs/images/diagnostics.png"><img src="docs/images/diagnostics.png" width="46%" alt="Live diagnostics showing the microphone and then Discord triggering ducking"></a>
  <a href="docs/images/recovery.png"><img src="docs/images/recovery.png" width="51%" alt="Volume recovery comparing current and original levels for three running apps and one offline app"></a>
</p>

## Downloads and help

The Windows x64 app uses the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).
The executable is unsigned. Each [release](https://github.com/joshricker/cDuck/releases/latest)
includes SHA-256 checksums and matching source. For v0.7.x or to refresh
the offline documentation, [upgrade with the ZIP](docs/GUIDE.md#updating-from-an-earlier-version).
The [in-app updater](docs/GUIDE.md#updates) replaces only the executable.

[Report a bug](https://github.com/joshricker/cDuck/issues/new?template=bug-report.yml)
or [suggest a feature](https://github.com/joshricker/cDuck/issues/new?template=feature-request.yml).
Include your cDuck and Windows versions and what the meters showed.
Review reports and screenshots before sharing. Leave out usernames,
device IDs and private conversations. [Privacy and local data](docs/GUIDE.md#privacy-and-local-data)

## License

Copyright © 2026 Codec. cDuck is written in Rust and distributed under the
[GNU GPL v3 only](LICENSE) with a [section 7 permission for WebView2](WEBVIEW2-EXCEPTION.txt).
It comes without warranty. Third-party components retain their own licenses.
