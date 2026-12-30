# cDuck changelog

## 0.10.0

This release includes the changes from the v0.9.9 development build.
Open **Updates** in cDuck v0.8.0 or later, or
[download the Windows ZIP](https://github.com/joshricker/cDuck/releases/tag/v0.10.0).
Your profiles and shortcuts carry over.

### Shortcut sounds

- [Choose your own shortcut sounds](docs/GUIDE.md#custom-shortcut-sounds).
  Pick a separate WAV, MP3 or Ogg file for On and Off, preview each one
  and keep Glass for either sound you leave blank. Paths stay on this PC.
- Adjust **Sound volume** from 0% to 100% (default 100%). Click a playing
  preview again to stop it.
- A warning appears beside missing or unreadable files in Settings.
  If cDuck can't load one, the shortcut uses Glass for that sound.

### On-screen indicator

- Show **Ducking on** or **Ducking off** when a hotkey or output device
  rule changes the state. Choose either or both events independently of
  the live reduction display. Set **On/off duration** from 0.5 to 10 seconds
  (default 2 seconds).
- [Customize the on-screen indicator](docs/GUIDE.md#customize-the-indicator)
  in Settings. Keep just the duck, the reduction percentage or the bar,
  or choose any combination of the five details. Hide **Source** to keep
  app names out of the indicator when sharing your screen.
- Drag the sample to place it, snap to one of nine positions or fine-tune
  the spacing. Follow the active display or use the primary display.
  Preview any event on the desktop without changing your audio.
- Your on/off setting carries over. The new default appearance uses 80%
  size, 90% overall opacity and 65% background opacity. To recreate the
  previous size and opacity, set all three to 100%.

### About and upgrades

- **What's new** opens after an upgrade. Dismiss it and reopen it any
  time from [Settings → About cDuck](docs/GUIDE.md#about-cduck).
  Release notes, licenses and third-party notices are built into the
  executable and work offline.
- cDuck [backs up your existing settings](docs/GUIDE.md#restore-settings-after-an-upgrade)
  as `settings.before-v0.10.0.json` in your data folder. If a different
  backup already exists, cDuck keeps both copies.

## 0.9.8

This release includes the reliability improvements from the v0.9.6
development build. If you're using v0.9.5, choose **Updates** in cDuck
or [download the Windows ZIP](https://github.com/joshricker/cDuck/releases/tag/v0.9.8).
Your profiles and shortcuts carry over.

### Window and tray

- Choose Gold, Mint, Blue, Violet or Rose in Settings. Preview an accent
  and theme together, then save them or cancel to keep your old colors.
- An optional on-screen indicator shows the trigger and current reduction
  while ducking. It stays off by default. Hover over the tray icon for
  the same information and the active profile.
- App icons look sharper on scaled displays. cDuck can use the local
  Discord, PTB or Canary icon even before a call starts.
- The full window can shrink to 640×480. It fits the monitor's work area
  when you open it, expand from compact mode or change display scaling.
  Settings and diagnostics also adapt to narrower windows.

### Background operation and volume recovery

- Starting minimized leaves WebView2 unloaded until you open the window.
  After 10 seconds in the tray, cDuck can release the window's browser
  when no dialog or Undo is open. Trigger monitoring and tray controls
  keep working.
- cDuck tries to restore volumes when Windows requests sleep or shutdown, then
  rediscovers microphones, apps and outputs on resume. A long gap in
  audio processing also prompts a fresh scan.
- cDuck saves recovery information before changing the Windows mixer
  during a fade. After an unexpected exit, restart cDuck to recover matching
  sessions. Manual slider changes still take priority.
- Added troubleshooting steps for device, settings and volume errors,
  plus automatic Windows build and test checks on GitHub.

## 0.9.5

This release includes all changes since v0.7.6. To upgrade from v0.7.x,
choose **Quit cDuck** in the tray, then [install the new Windows ZIP](docs/GUIDE.md#updating-from-an-earlier-version).
Your saved profiles carry over.

### Output devices

- Switch profiles, pause ducking or enable it when the default Windows
  playback device changes. **Automatic switching** is off by default.
- Use **Assign speakers and headset** to label each device. Pick from a list
  or switch outputs in Windows and click **Use current**. Even two devices
  with identical names can have different rules. Rules stay on this PC.

### Shortcuts and sounds

- Change the global ducking shortcut in **Settings**. The default remains
  **Ctrl+Shift+D**. cDuck checks for conflicts before saving.
- Hear a rising cue when the shortcut turns ducking on and a double cue
  when it turns ducking off. Preview **Glass** (default), **Spark**,
  **Switch**, **Drop** or **Original**, or mute the sounds.

### Desktop and profiles

- Choose triggers and a reduction in the optional first-run setup.
- Use the wider **Settings** window, light theme, compact view and local
  app icons. The duck animates when ducking starts.
- Switch profiles from the tray and see ducking status on the tray icon.
- Export a profile as JSON and review imports before adding them as
  separate, inactive profiles.
- Updated the README and illustrated guide with new screenshots.

### Diagnostics and volume recovery

- Open **Live diagnostics** to see the last 100 events, trigger levels,
  playback sessions and devices. Export a local text report without app
  names, device names or audio.
- Use **Targets → Volume recovery** to restore one live session while the
  others stay ducked. Manual mixer adjustments take priority.

### Updates

- cDuck checks GitHub after launch and daily. Choose manual checks or
  automatic downloads in **Settings → Software updates**. You decide when
  to install and restart. cDuck keeps a backup of the previous executable.

## 0.7.6

- Capitalized **Codec** in Settings, command-line help, Windows file
  properties, documentation and copyright notices. Audio behavior and
  saved profiles are unchanged.

## 0.7.5

This release updates the distribution and documentation. Ducking behavior
and saved profiles are unchanged from 0.7.4.

- Added an illustrated [user guide](docs/GUIDE.md) with Discord, microphone
  and push-to-talk setup. Both ZIPs include the guide and its screenshots.
- Licensed cDuck under [GNU GPL v3 only](LICENSE) with an
  [additional permission for WebView2](WEBVIEW2-EXCEPTION.txt).
- Packaging now checks for local build paths and includes the WebView2 and
  Rust standard library notices. Each Windows ZIP comes with a matching
  source ZIP and SHA-256 checksums.

## 0.7.4

- New Discord triggers start with **Isolate app audio** enabled. Existing
  profiles keep their settings. To enable isolation on an existing trigger,
  click the sliders beside **Discord**, turn on the option and click **Save**.
- The title bar now shows the version. The volume preview button is now
  labeled **Preview for 2s**.

## 0.7.3

- Added **Isolate app audio** to help keep game sounds from triggering
  ducking during quiet voice calls.

## 0.7.2

- Remove a trigger directly from its row and use **Undo** to restore it.
- If an app closes while ducked, cDuck can recognize its reduced volume
  when it reopens and avoid lowering it a second time.

## 0.7.1

- Added optional **Direct mic metering** for microphones that appear
  silent outside a call. Moved the level readout away from the trigger switch.

## 0.7.0

- Added **Start with Windows** to launch cDuck when you sign in.

## Earlier versions

| Version | Change |
| --- | --- |
| 0.6.2 | New profiles default to 80% reduction. Saved levels stay unchanged. |
| 0.6.1 | Ducking starts enabled when the desktop app launches. |
| 0.6.0 | Each profile can use a keyboard shortcut or mouse button for push to talk. |
| 0.5.0 | Added the desktop interface, profile switching and system tray controls. |
| 0.4.0 | Added automatic ducking and restoration of each app's original volume. |
| 0.3.0 | Saved triggers follow apps and audio inputs across restarts. |
| 0.2.0 | Added live meters and automatic discovery of new audio sessions. |
| 0.1.0 | The command line lists playback devices, app sessions and inputs. |
