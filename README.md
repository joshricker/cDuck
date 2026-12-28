<p align="center">
  <img src="docs/images/header.svg" width="100%" alt="cDuck — Audio ducking for Windows">
</p>

<p align="center">
  <a href="https://github.com/joshricker/cDuck/releases/latest"><img src="docs/images/windows.svg" alt="Download for Windows x64"></a>
  <a href="CHANGELOG.md"><img src="docs/images/version.svg" alt="Source version 0.9.5"></a>
  <a href="LICENSE"><img src="docs/images/license.svg" alt="GNU GPL v3 only"></a>
</p>

**cDuck** lowers your game and music when you or a teammate speaks. Use
Discord, your microphone or a push-to-talk button as a trigger. When the
conversation pauses, each app fades back to its own volume.

[**Download for Windows x64**](https://github.com/joshricker/cDuck/releases/latest) · [Release guide](https://github.com/joshricker/cDuck/blob/v0.7.6/docs/GUIDE.md) · [Build from source](DEVELOPMENT.md) · [Changelog](CHANGELOG.md)

**Which version am I looking at?** The Windows download is **v0.7.6**.
The screenshots show **v0.9.5** on the `main` branch. See
[what’s new in the development build](#development-preview) if you want
headset switching, shortcut sounds or live diagnostics.

![The Gaming profile with Discord above its threshold, the mic below it and four apps ducked by 80%](docs/images/cduck.png)

*Discord stays at full volume. With an 80% reduction, Apex Rally drops
from 100% to 20% and Pulse Music drops from 60% to 12%.*

## Your first call

1. Download the **-windows-x64.zip** file from the [latest release](https://github.com/joshricker/cDuck/releases/latest).
   Extract it to a folder you plan to keep and open **cDuck.exe**.
2. Start a call and play some music. Ducking starts on. The default
   triggers are Discord and your Windows communications microphone.
3. Choose **All except triggers** to include new apps automatically.
   To lower just one game, choose **Selected apps → Add target**.
4. Click **Preview for 2s**. Adjust **Reduction** and the fade times, then
   drag each yellow threshold marker above background noise and below speech.

Press <kbd>Ctrl</kbd> + <kbd>Shift</kbd> + <kbd>D</kbd> to pause or resume.
Closing the window sends cDuck to the tray. Choose **Quit cDuck** to exit.

| During a call | What to do |
| --- | --- |
| Only teammates should trigger ducking | Leave Discord on and turn off the mic trigger. |
| I use push to talk | Match your chat app’s [key or mouse button](docs/GUIDE.md#use-push-to-talk). Turn off the mic trigger to use only the button for your voice. |
| Music should keep playing at full volume | Add your music player to **Exclusions**. |
| Game sounds trigger Discord | Check [Isolate app audio](docs/GUIDE.md#discord-audio-isolation). It starts on for new Discord triggers. Notifications and streams can still trigger ducking. |
| My mic stays silent outside calls | Try [Direct mic metering](docs/GUIDE.md#if-the-microphone-stays-silent). This opens the mic while the trigger is active. cDuck discards the audio locally. |

cDuck picks up new Discord sessions when you restart Discord or rejoin
a call. If you want different settings for each game, duplicate a profile
from the menu beside the duck.

## Development preview

The following features are on `main` and **aren’t in the v0.7.6 download**.
[Build the current source](DEVELOPMENT.md) or browse the [illustrated guide](docs/GUIDE.md).

### Switch profiles with your headset

In **Settings → Output devices**, turn on [Automatic switching](docs/GUIDE.md#output-devices).
Choose **Pause ducking** for the speakers and **Enable with Gaming** for
the headset. Switch the default Windows output and cDuck follows, even in
the tray. If both devices have the same name, use **Assign speakers and
headset → Use current** to identify them one at a time.

![Wider Settings window with startup and sound controls side by side, speakers set to pause ducking and the headset set to enable Gaming](docs/images/outputs.png)

### Make cDuck fit your setup

| Feature | What you can do |
| --- | --- |
| [Shortcut and sounds](docs/GUIDE.md#ducking-shortcut-and-sounds) | Change the global shortcut. Preview the rising **On** cue and double **Off** cue in Glass, Spark, Switch, Drop or Original. Mute both sounds if you prefer. |
| [Quick setup](docs/GUIDE.md#get-started) | Pick triggers and a reduction on first launch, or keep the defaults. Existing profiles carry over. |
| [Compact window and tray](docs/GUIDE.md#window-and-tray) | Keep just the meters in view. Choose a light theme, find apps by their icons and switch profiles from the tray. The duck icon shows when ducking is active or paused. |
| [Profile sharing](docs/GUIDE.md#transfer-a-profile) | Export a profile as JSON. Review an import before adding it as a separate profile. Output rules stay on the original PC. |
| [Updates](docs/GUIDE.md#updates) | Check GitHub manually or automatically. Allow background downloads if you like and choose when to install and restart. |

<details>
<summary>See the compact window and shortcut controls in the light theme</summary>

<p align="center">
  <img src="docs/images/compact.png" width="430" alt="Compact window with Mouse 4 for push to talk, a live Discord meter and the mic below threshold">
</p>

![Light Settings window with the default Ctrl+Shift+D shortcut, Glass selected and buttons to preview both sounds](docs/images/settings.png)

</details>

### Find out why the volume changed

[**Live diagnostics**](docs/GUIDE.md#live-diagnostics) shows which trigger
fired, when the fade started and how each audio session changed.
[**Volume recovery**](docs/GUIDE.md#volume-recovery) lets you restore a
single app while the others stay quiet. If an app closes while ducked,
cDuck checks its saved level when it returns.

<p align="center">
  <a href="docs/images/diagnostics.png"><img src="docs/images/diagnostics.png" width="46%" alt="Live diagnostics showing the microphone and then Discord triggering ducking"></a>
  <a href="docs/images/recovery.png"><img src="docs/images/recovery.png" width="51%" alt="Volume recovery comparing current and original levels, with Restore available for three live apps"></a>
</p>

## Help and feedback

The Windows app uses the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).
The executable is unsigned. Each release includes SHA-256 checksums and
matching source. If you use v0.7.x, [update manually](docs/GUIDE.md#updating-from-an-earlier-version).

[Report a bug](https://github.com/joshricker/cDuck/issues/new?template=bug-report.yml)
or [suggest a feature](https://github.com/joshricker/cDuck/issues/new?template=feature-request.yml).
Include your cDuck and Windows versions and what the meters showed.
Review any reports or screenshots before sharing. Leave out usernames,
device IDs and private conversations. [Privacy and local data](docs/GUIDE.md#privacy-and-local-data)

## License

Copyright © 2026 Codec. cDuck is written in Rust and distributed under the
[GNU GPL v3 only](LICENSE) with a [section 7 permission for WebView2](WEBVIEW2-EXCEPTION.txt).
It comes without warranty. Third-party components retain their own licenses.
