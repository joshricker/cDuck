# cDuck changelog

## 0.9.5 (unreleased)

- Widened **Settings** and put window options beside the ducking shortcut
  and sound previews. The saved key and sound remain visible when the
  shortcut is off.
- **Output devices** now shows device assignments beside their actions.
  **Save** and **Cancel** stay visible when the device list needs scrolling.
- Refreshed the README and user guide with new screenshots, including
  the light theme, output rules and shortcut sounds.

## 0.9.4 (unreleased)

- Added optional **Assign speakers and headset** controls under **Settings →
  Output devices**. Pick each device from a list or click **Use current** after
  switching outputs in Windows. **Swap devices** reverses the assignments.
- Outputs with identical names now have numbers to help tell them apart.
  Existing rules still work without assigning either role.

## 0.9.3 (unreleased)

- Added **Settings → Output devices → Automatic switching**. Choose whether
  to pause ducking, enable it, or enable it with a specific profile when
  Windows changes the default playback device.
- Automatic switching starts off. Turning it off keeps the saved rules,
  current profile and ducking state. Rules stay local to this PC.

## 0.9.2 (unreleased)

- Choose **Glass**, **Spark**, **Switch**, **Drop** or **Original** in
  **Settings → Toggle ducking shortcut → Sound style**. Use the on and off
  buttons to preview a pair before saving it for all profiles.
- **Glass** is the new default. Upgrading keeps your shortcut and leaves
  shortcut sounds off if you previously muted them.

## 0.9.1 (unreleased)

- Change the global ducking shortcut in **Settings**. The default stays
  **Ctrl+Shift+D**. cDuck checks for conflicts with other applications
  and push-to-talk keys across profiles before saving the new shortcut.
- Hear one rising chirp when the shortcut turns ducking on and two lower
  chirps when it turns ducking off. Preview both sounds or silence them
  in **Settings**.

## 0.9.0 (unreleased)

- Added app icons from local Windows executables, a light theme, a compact
  window, a short duck animation and a tray icon that shows ducking status.
- Added optional quick setup on first launch. Existing settings carry over.
- Switch profiles from the tray. Export the active profile as JSON or review
  an import and add it as a separate, inactive profile.
- Open **Targets → Volume recovery** to inspect saved levels. Restore one
  live session without affecting the other apps or losing manual adjustments.

## 0.8.0 (unreleased)

- Added **Live diagnostics** with recent activity, trigger readings, individual
  playback volumes and audio devices. The last 100 events stay in memory.
  You can save a local text report without app names, device names or audio.
- Added automatic GitHub release checks after launch and daily. Settings
  also offers automatic downloads or manual checks. You choose when to
  install and restart. cDuck keeps a backup of the previous executable.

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
