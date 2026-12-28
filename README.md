<p align="center">
  <img src="docs/images/header.svg" width="100%" alt="cDuck — Audio ducking for Windows">
</p>

<p align="center">
  <a href="https://github.com/joshricker/cDuck/releases/latest"><img src="docs/images/windows.svg" alt="Download for Windows x64"></a>
  <a href="CHANGELOG.md"><img src="docs/images/version.svg" alt="Source version 0.9.4"></a>
  <a href="LICENSE"><img src="docs/images/license.svg" alt="GNU GPL v3 only"></a>
</p>

**cDuck** turns down your game and music when you or a teammate speaks.
When the call goes quiet, each app fades back to its own volume.
Use your microphone, Discord, or a push-to-talk key to trigger the change.

[**Download for Windows**](https://github.com/joshricker/cDuck/releases/latest) · [User guide](docs/GUIDE.md) · [Changelog](CHANGELOG.md)

The screenshots show the v0.9.0 development build. See the release notes
for the features included in the latest download.

![cDuck’s Gaming profile with Discord triggering an 80% reduction while the microphone stays below its threshold](docs/images/cduck.png)

*In this example, an 80% reduction takes Hades from 100% to 20% and Spotify
from 60% to 12%. Discord stays at its original volume.*

## Get started

Download the ZIP ending in **-windows-x64.zip** from the
[latest release](https://github.com/joshricker/cDuck/releases/latest).
Extract it to a folder you plan to keep and open **cDuck.exe**.
The app uses the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).
The executable is unsigned. The release includes SHA-256 checksums and
matching source code.

Starting with **v0.8.0**, cDuck [checks GitHub for updates](docs/GUIDE.md#updates)
after launch and daily. In Settings you can enable automatic downloads or
switch to manual checks. You decide when to restart. If you're running
v0.7.x, [update manually](docs/GUIDE.md#updating-from-an-earlier-version).

1. **Start a call and play some music.** The default profile watches Discord
   and your Windows communications microphone. Ducking starts on.
2. **Choose what gets quieter.** Keep **All except triggers** to include new
   apps automatically, or choose **Selected apps → Add target** for just your
   game or music player.
3. **Listen and adjust.** Click **Preview for 2s**. Set **Reduction** to taste
   and drag each yellow trigger marker above background noise and below speech.

The default pause and resume shortcut is <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>D</kbd>.
Starting in v0.9.1, [change the shortcut and preview both sounds](docs/GUIDE.md#ducking-shortcut-and-sounds)
in **Settings**. One rising sound means on. Two lower sounds mean off.
In v0.9.2, choose from five sound styles. **Glass** is the default.
Closing the window sends cDuck to the tray by default. Choose **Quit cDuck** to exit.

[Build from source](DEVELOPMENT.md) · [Start with Windows](docs/GUIDE.md#start-with-windows) · [Privacy](docs/GUIDE.md#privacy-and-local-data)

## Set up your call

| What you want | What to change |
| --- | --- |
| Hear teammates over the game | Leave **Discord** on. Turn off the mic trigger if your own voice shouldn’t lower the game. |
| Use push to talk | Set the same [key or mouse button](docs/GUIDE.md#use-push-to-talk) as your chat app. Turn off the mic trigger and leave Discord on. |
| Duck only on a headset | In v0.9.4, turn on [Automatic switching](docs/GUIDE.md#output-devices) in **Settings → Output devices**. Open **Assign speakers and headset** and click **Use current** for each Windows output. |
| Keep music at its usual volume | Add your music player to **Exclusions**. |
| Give each game different settings | Duplicate your profile using the menu beside the duck. Adjust the targets and fades for that game. |
| Move a profile to another PC | Use [Export active and Import profile](docs/GUIDE.md#transfer-a-profile) in the profile menu. |
| Keep an eye on the mic during a game | Click [Compact window](docs/GUIDE.md#window-and-tray) beside Settings. Right-click the tray icon to switch profiles. |
| Bring one app back to its usual level | Open [Volume recovery](docs/GUIDE.md#volume-recovery) under Targets and choose the session to restore. |

**Restarting Discord or rejoining a call?** cDuck picks up the new audio
sessions automatically. New Discord triggers use
[isolated audio](docs/GUIDE.md#discord-audio-isolation) to keep game sounds
out of the Discord meter on supported Windows builds. Discord notifications
and streams can still trigger ducking.

**Mic meter stuck on Silent?** Try [Direct mic metering](docs/GUIDE.md#if-the-microphone-stays-silent).
This optional mode opens the mic even outside a call. cDuck measures audio
locally and discards it without saving or sending it anywhere.

## Help and feedback

**Unexpected ducking?** In v0.8.0 or later, open [Diagnostics](docs/GUIDE.md#live-diagnostics)
to see which trigger fired and compare each app's original and current volume.
You can save a text report locally and review it before sharing.

[Report a bug](https://github.com/joshricker/cDuck/issues/new?template=bug-report.yml)
or [suggest a feature](https://github.com/joshricker/cDuck/issues/new?template=feature-request.yml).
For audio issues, include your cDuck and Windows versions and what the meters
showed. Leave out usernames, device IDs and private conversations.

## License

Copyright © 2026 Codec. cDuck is written in Rust and distributed under the
[GNU GPL v3 only](LICENSE) with a [section 7 permission for WebView2](WEBVIEW2-EXCEPTION.txt).
It comes without warranty. Third-party components retain their own licenses.
