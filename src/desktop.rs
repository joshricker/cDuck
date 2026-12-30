// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Desktop shell. The webview only renders state. Audio stays on the worker
//! thread even while the window is hidden, resized, or waiting for user input.

mod cue;
mod display;
mod indicator;
mod overlay;
mod power;
use indicator::Indicator;

use crate::{
    config::{self, Settings},
    profile_io, report,
    shortcut::Registered,
    startup, updates,
    worker::{self, Worker},
};
use global_hotkey::GlobalHotKeyEvent;
use serde_json::{Value, json};
use std::{
    cell::Cell,
    error::Error,
    time::{Duration, Instant},
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::{
        run_return::EventLoopExtRunReturn,
        windows::{EventLoopBuilderExtWindows, WindowExtWindows},
    },
    window::{Icon, Theme, Window, WindowBuilder},
};
use tray_icon::{
    MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu},
};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, WAIT_OBJECT_0},
        System::Threading::{CreateEventW, SetEvent, WaitForSingleObject},
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{HSTRING, Owned, w},
};
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

const ICON: &[u8; 64 * 64 * 4] = include_bytes!("../ui/duck.rgba");
const BACKGROUND: (u8, u8, u8, u8) = (18, 20, 23, 255);

fn document() -> String {
    include_str!("../ui/index.html")
        .replace(
            "<head>",
            r#"<head><meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'">"#,
        )
        .replace("duck.svg", &format!("data:image/svg+xml;base64,{}", include_str!("../ui/duck.base64").trim()))
        .replace(r#"<link rel="stylesheet" href="style.css">"#, concat!("<style>", include_str!("../ui/style.css"), "</style>"))
        .replace(r#"<link rel="stylesheet" href="diagnostics.css">"#, concat!("<style>", include_str!("../ui/diagnostics.css"), "</style>"))
        .replace(r#"<link rel="stylesheet" href="desktop.css">"#, concat!("<style>", include_str!("../ui/desktop.css"), "</style>"))
        .replace(r#"<link rel="stylesheet" href="indicator.css">"#, concat!("<style>", include_str!("../ui/indicator.css"), "</style>"))
        .replace(r#"<link rel="stylesheet" href="about.css">"#, concat!("<style>", include_str!("../ui/about.css"), "</style>"))
        .replace(r#"<script src="about.js"></script>"#, concat!("<script>", include_str!("../ui/about.js"), "</script>"))
        .replace(r#"<script src="indicator.js"></script>"#, concat!("<script>", include_str!("../ui/indicator.js"), "</script>"))
        .replace(r#"<script src="desktop.js"></script>"#, concat!("<script>", include_str!("../ui/desktop.js"), "</script>"))
        .replace(r#"<script src="app.js"></script>"#, concat!("<script>", include_str!("../ui/app.js"), "</script>"))
        .replace(r#"<script src="diagnostics.js"></script>"#, concat!("<script>", include_str!("../ui/diagnostics.js"), "</script>"))
}

// A second launch requests that the running desktop come out of the tray.
// Local scopes this auto-reset event to the current Windows login session.
struct Activation(Owned<HANDLE>);

impl Activation {
    fn claim(name: &str) -> windows::core::Result<Option<Self>> {
        let name = HSTRING::from(name);
        // SAFETY: The named event has no inherited handles or custom security
        // attributes. Read last error before another system call can change it.
        unsafe {
            let handle = CreateEventW(None, false, false, &name)?;
            let existing = GetLastError() == ERROR_ALREADY_EXISTS;
            let event = Owned::new(handle);
            if existing {
                SetEvent(*event)?;
                return Ok(None);
            }
            Ok(Some(Self(event)))
        }
    }

    fn requested(&self) -> bool {
        // SAFETY: We own this event handle. A zero timeout never blocks the UI.
        unsafe { WaitForSingleObject(*self.0, 0) == WAIT_OBJECT_0 }
    }
}

struct Tray {
    icon: TrayIcon,
    open: MenuItem,
    toggle: MenuItem,
    profiles: Submenu,
    choices: Vec<CheckMenuItem>,
    indicator: Option<Indicator>,
    activity: (bool, String, u8),
    active_name: String,
    updates: MenuItem,
    quit: MenuItem,
    enabled: bool,
    shortcut: Option<Registered>,
    shortcut_error: Option<String>,
}

impl Tray {
    fn new(worker: &Worker) -> Result<Self, Box<dyn Error>> {
        let open = MenuItem::new("Open cDuck", true, None);
        let toggle = MenuItem::new("Toggle ducking", true, None);
        let profiles = Submenu::new("Profiles", true);
        let updates = MenuItem::new("Updates…", true, None);
        let quit = MenuItem::new("Quit cDuck", true, None);
        let menu = Menu::with_items(&[
            &open,
            &toggle,
            &profiles,
            &updates,
            &PredefinedMenuItem::separator(),
            &quit,
        ])?;
        let icon = TrayIconBuilder::new()
            .with_icon(tray_icon::Icon::from_rgba(ICON.to_vec(), 64, 64)?)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;
        let mut tray = Self {
            icon,
            open,
            toggle,
            profiles,
            choices: Vec::new(),
            indicator: None,
            activity: Default::default(),
            active_name: String::new(),
            updates,
            quit,
            enabled: !worker.enabled,
            shortcut: None,
            shortcut_error: None,
        };
        tray.sync_profiles(&worker.settings)?;
        tray.set_enabled(worker.enabled);
        tray.indicate(&Default::default());
        tray.set_shortcut(&worker.settings, false);
        Ok(tray)
    }

    fn set_enabled(&mut self, enabled: bool) {
        if enabled != self.enabled {
            self.enabled = enabled;
            self.toggle.set_text(if enabled {
                "Pause ducking"
            } else {
                "Enable ducking"
            });
        }
    }

    fn sync_profiles(&mut self, settings: &Settings) -> Result<(), Box<dyn Error>> {
        // Windows treats & as a mnemonic. Display the literal profile name.
        while self.choices.len() > settings.profiles.len() {
            self.profiles.remove(self.choices.last().unwrap())?;
            self.choices.pop();
        }
        for (index, profile) in settings.profiles.iter().enumerate() {
            let name = profile.name.replace('&', "&&");
            let active = index == settings.active;
            if let Some(item) = self.choices.get(index) {
                item.set_text(name);
                item.set_checked(active);
            } else {
                let item = CheckMenuItem::new(name, true, active, None);
                self.profiles.append(&item)?;
                self.choices.push(item);
            }
        }
        if self.active_name != settings.profile().name {
            self.active_name.clone_from(&settings.profile().name);
            self.indicator = None;
        }
        Ok(())
    }

    fn indicate(&mut self, activity: &(bool, String, u8)) {
        let state = Indicator::state(self.enabled, activity.0);
        let changed = self.indicator != Some(state);
        if !changed && self.activity == *activity {
            return;
        }
        if changed && let Ok(icon) = tray_icon::Icon::from_rgba(state.pixels(), 64, 64) {
            let _ = self.icon.set_icon(Some(icon));
        }
        let _ = self
            .icon
            .set_tooltip(Some(state.tooltip(&self.active_name, activity)));
        self.activity.clone_from(activity);
        self.indicator = Some(state);
    }

    fn set_shortcut(&mut self, settings: &Settings, capturing: bool) {
        self.shortcut_error = None;
        if !settings.hotkey || capturing {
            self.shortcut = None;
        } else if self.shortcut.is_none() {
            match Registered::new(settings.toggle_key) {
                Ok(key) => self.shortcut = Some(key),
                Err(error) => self.shortcut_error = Some(error),
            }
        }
    }
}

enum DesktopEvent {
    Ipc(String),
    CanUnload(Instant),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum StatusSource {
    Hotkey,
    Output,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
struct Confirmation {
    enabled: bool,
    source: StatusSource,
}

impl Confirmation {
    fn label(self) -> &'static str {
        match self.source {
            StatusSource::Hotkey => "Hotkey",
            StatusSource::Output => "Output switch",
        }
    }

    fn allowed(self, settings: &Settings) -> bool {
        settings.show_indicator
            && match self.source {
                StatusSource::Hotkey => settings.indicator_events.hotkey,
                StatusSource::Output => settings.indicator_events.output,
            }
    }

    fn draw(
        self,
        overlay: &mut overlay::Overlay,
        accent: config::Accent,
        style: config::IndicatorStyle,
    ) -> Result<(), String> {
        overlay.confirmation(self.enabled, self.label(), accent.rgb(), style)
    }
}

// A newer change replaces the last message. Never queue old states behind
// live activity, or leave an outdated confirmation after a manual override.
#[derive(Default)]
struct Status(Option<(Confirmation, Instant)>);

impl Status {
    fn changed(
        &mut self,
        previous: bool,
        enabled: bool,
        source: StatusSource,
        settings: &Settings,
        now: Instant,
    ) {
        if previous != enabled {
            let event = Confirmation { enabled, source };
            self.0 = event.allowed(settings).then_some((
                event,
                now + Duration::from_millis(settings.indicator.confirmation_ms.into()),
            ));
        }
    }

    fn current(
        &mut self,
        enabled: bool,
        settings: &Settings,
        now: Instant,
    ) -> Option<Confirmation> {
        let (event, end) = self.0?;
        if event.enabled == enabled && now < end && event.allowed(settings) {
            return Some(event);
        }
        self.0 = None;
        None
    }
}

// A visual sample never enters the audio worker, tray state or diagnostics.
#[derive(serde::Deserialize)]
struct IndicatorSample {
    confirmation: Option<Confirmation>,
    style: config::IndicatorStyle,
    accent: config::Accent,
    id: u32,
    screen: bool,
}

impl IndicatorSample {
    const SOURCE: &'static str = "Discord";
    const DURATION: Duration = Duration::from_secs(5);

    fn image(&self, percent: u8) -> Option<String> {
        let (width, height, pixels) = if let Some(status) = self.confirmation {
            overlay::preview_confirmation(
                self.style,
                status.enabled,
                status.label(),
                self.accent.rgb(),
            )?
        } else {
            overlay::preview(self.style, Self::SOURCE, percent, self.accent.rgb())?
        };
        crate::app_icons::png_url(width, height, &pixels)
    }
}

struct Desktop {
    worker: Worker,
    cues: cue::Library,
    updater: updates::Updater,
    tray: Tray,
    overlay: overlay::Overlay,
    status: Status,
    indicator_sample: Option<(IndicatorSample, Instant)>,
    indicator_error: Option<String>,
    view: Option<WebView>,
    context: WebContext,
    proxy: EventLoopProxy<DesktopEvent>,
    hidden_since: Option<Instant>,
    safe_to_unload: bool,
    cached_icons: Option<Value>,
    foreground: bool,
    open_updates: bool,
    window: Window,
    ready: bool,
    first_launch: bool,
    whats_new: bool,
    pending_profile: Option<config::Profile>,
    full_size: Option<(LogicalSize<f64>, bool)>,
    fit_pending: bool,
    capturing: bool,
    error: Option<String>,
}

impl Desktop {
    fn set_compact(&mut self, compact: bool) {
        // Remember the regular window size only for this session.
        if compact && self.full_size.is_none() {
            let maximized = self.window.is_maximized();
            if maximized {
                self.window.set_maximized(false);
            }
            let size = self
                .window
                .inner_size()
                .to_logical(self.window.scale_factor());
            self.full_size = Some((size, maximized));
            self.window
                .set_min_inner_size(Some(LogicalSize::new(350., 240.)));
            self.window.set_inner_size(LogicalSize::new(430., 332.));
        } else if !compact && let Some((size, maximized)) = self.full_size.take() {
            self.window.set_maximized(false);
            self.window.set_min_inner_size(Some(display::MIN_SIZE));
            self.window.set_inner_size(size);
            self.window.set_maximized(maximized);
            display::fit(&self.window);
        }
    }

    fn sync_preferences(&mut self) {
        let settings = &self.worker.settings;
        if let Err(e) = self.tray.sync_profiles(settings) {
            self.error = Some(format!("Could not update the tray profiles. {e}"));
        }
        let (title, content) = if settings.light_theme {
            (Theme::Light, wry::Theme::Light)
        } else {
            (Theme::Dark, wry::Theme::Dark)
        };
        self.window.set_theme(Some(title));
        if let Some(view) = &self.view {
            let _ = view.set_theme(content);
        }
    }

    fn switch_profile(&mut self, index: usize) {
        if index < self.worker.settings.profiles.len() && index != self.worker.settings.active {
            self.capture(false);
            let mut next = self.worker.settings.clone();
            next.active = index;
            self.send(&json!({"type":"save","settings":next}).to_string());
            self.settings();
        }
        // A native check item also toggles itself when selected a second time.
        self.sync_preferences();
    }

    fn profile_action(&mut self, action: &str) -> Result<Value, String> {
        let owner = HWND(self.window.hwnd() as _);
        match action {
            "importProfile" => {
                self.pending_profile = None;
                let profile = profile_io::import(owner, &self.worker.settings)?;
                self.pending_profile = profile;
                Ok(json!({"preview":self.pending_profile}))
            }
            "addProfile" => {
                let profile = self
                    .pending_profile
                    .take()
                    .ok_or("Please choose a profile file.")?;
                let next = profile_io::add(&self.worker.settings, profile)?;
                let name = next.profiles.last().unwrap().name.clone();
                self.worker.save(next)?;
                self.sync_preferences();
                self.settings();
                Ok(json!({"added":name}))
            }
            "exportProfile" => {
                let saved = profile_io::export(owner, self.worker.settings.profile())?;
                Ok(json!({"exported":saved}))
            }
            _ => unreachable!(),
        }
    }

    fn update_status(&self) {
        let label = self
            .updater
            .offered()
            .map_or_else(|| "Updates…".to_owned(), |v| format!("Update to v{v}…"));
        self.tray.updates.set_text(label);
        if self.ready {
            let status = self.updater.snapshot();
            self.script(&format!("window.cduckUpdate({status})"));
        }
    }

    fn script(&self, script: &str) {
        if let Some(view) = &self.view {
            let _ = view.evaluate_script(script);
        }
    }

    // Do not spin up a browser just to run the tray controller. The audio
    // worker, update checker, menu and hotkeys are independent of this view.
    fn ensure_view(&mut self) -> wry::Result<()> {
        if self.view.is_some() {
            return Ok(());
        }
        let proxy = self.proxy.clone();
        let initial_navigation = Cell::new(true);
        let view = WebViewBuilder::new_with_web_context(&mut self.context)
            .with_html(document())
            .with_theme(wry::Theme::Dark)
            .with_background_color(BACKGROUND)
            .with_browser_accelerator_keys(false)
            .with_default_context_menus(false)
            .with_devtools(false)
            .with_permission_handler(|_| wry::PermissionResponse::Deny)
            // NavigateToString loads our embedded page. Keep the IPC bridge
            // private by blocking subsequent navigation and external windows.
            .with_navigation_handler(move |uri| {
                initial_navigation.replace(false)
                    && (uri == "about:blank" || uri.starts_with("data:text/html"))
            })
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_ipc_handler(move |request| {
                let _ = proxy.send_event(DesktopEvent::Ipc(request.into_body()));
            })
            .build(&self.window)?;

        self.view = Some(view);
        self.sync_preferences();
        Ok(())
    }

    fn sync_visibility(&mut self) {
        let foreground = self.window.is_visible() && !self.window.is_minimized();
        if !foreground {
            self.indicator_sample = None;
            if self.foreground {
                self.cues.stop_preview();
                self.script("window.cduckCueResult?.(null, 0)");
            }
        }
        if self.view.is_some() && self.ready && !self.window.is_visible() {
            if self.hidden_since.is_none() {
                let since = Instant::now();
                self.hidden_since = Some(since);
                let proxy = self.proxy.clone();
                // Keep the browser for an open dialog, unsaved edits or an
                // active Undo. A late response cannot close a reopened view.
                if let Some(view) = &self.view {
                    let _ = view.evaluate_script_with_callback(
                        "!document.querySelector('dialog[open]') && document.getElementById('triggerUndo').hidden",
                        move |result| {
                            if result == "true" {
                                let _ = proxy.send_event(DesktopEvent::CanUnload(since));
                            }
                        },
                    );
                }
            }
            if self.safe_to_unload
                && self
                    .hidden_since
                    .is_some_and(|when| when.elapsed() >= Duration::from_secs(10))
            {
                self.ready = false;
                self.view = None;
            }
        } else {
            self.hidden_since = None;
            self.safe_to_unload = false;
        }
        if self.foreground == foreground {
            return;
        }
        self.foreground = foreground;
        self.worker.set_visible(foreground);
        if let Some(view) = &self.view {
            // Preserve unsaved forms and the compact layout while WebView2
            // reclaims resources. Older runtimes can ignore the memory hint.
            let _ = view.set_visible(foreground);
            let level = if foreground {
                wry::MemoryUsageLevel::Normal
            } else {
                wry::MemoryUsageLevel::Low
            };
            let _ = view.set_memory_usage_level(level);
        }
    }

    fn show(&mut self) {
        if let Err(e) = self.ensure_view() {
            crate::show_error(&format!(
                "Could not open cDuck’s window. Check the Microsoft Edge WebView2 Runtime and try again. Audio control is still available in the tray.\n\n{e}"
            ));
            return;
        }
        self.window.set_minimized(false);
        display::fit(&self.window);
        self.window.set_visible(true);
        self.sync_visibility();
        self.window.set_focus();
        if let Some(view) = &self.view {
            let _ = view.focus();
        }
    }

    fn toggle(&mut self) {
        let message = json!({"type":"enable", "enabled":!self.worker.enabled});
        self.send(&message.to_string());
    }

    fn settings(&self) {
        if let Ok(settings) = serde_json::to_string(&self.worker.settings) {
            self.script(&format!("window.cduckSettings({settings})"));
        }
    }

    fn outputs(&self) {
        if let Ok(devices) = serde_json::to_string(self.worker.outputs.as_ref()) {
            self.script(&format!("window.cduckOutputs({devices})"));
        }
    }

    fn sync_outputs(&mut self) {
        let previous = self.worker.settings.active;
        let was_enabled = self.worker.enabled;
        let changed = self.worker.sync_outputs();
        // Local actions update worker.enabled immediately. Only an output
        // rule can change it on sync, even if the device list arrived earlier.
        self.status.changed(
            was_enabled,
            self.worker.enabled,
            StatusSource::Output,
            &self.worker.settings,
            Instant::now(),
        );
        self.tray.set_enabled(self.worker.enabled);
        if self.ready && changed {
            self.outputs();
        }
        let active = self.worker.settings.active;
        if active != previous {
            self.sync_preferences();
            if self.ready {
                self.script(&format!("window.cduckOutputProfile({active})"));
            }
        }
    }

    fn send(&mut self, message: &str) {
        self.error = self.worker.send(message).err();
        if self.error.is_some() {
            self.settings();
            self.show();
        }
        self.tray.set_enabled(self.worker.enabled);
    }

    fn capture(&mut self, active: bool) {
        if active == self.capturing {
            return;
        }
        self.capturing = active;
        // Release the global binding while either shortcut picker has focus.
        self.tray.set_shortcut(&self.worker.settings, active);
        self.send(&json!({"type":"capture", "active":active}).to_string());
    }

    fn save(&mut self, settings: Value, startup: Option<bool>) -> Result<(), String> {
        self.capture(false);
        // Reserve the new shortcut before changing anything on disk. If the
        // combination is taken or the save fails, the old one stays active.
        let next: Settings = serde_json::from_value(settings).map_err(|e| e.to_string())?;
        self.cues.validate(&next.custom_sounds)?;
        let previous = &self.worker.settings;
        let change = previous.hotkey != next.hotkey || previous.toggle_key != next.toggle_key;
        let replacement = if change && next.hotkey {
            Some(Registered::new(next.toggle_key)?)
        } else {
            None
        };
        self.worker.save(next)?;
        self.cues.sync(&self.worker.settings);
        if change {
            self.tray.shortcut = replacement;
            self.tray.shortcut_error = None;
        }
        self.error = None;
        // Only an explicit change in preferences touches the Startup folder.
        if let Some(enabled) = startup
            && let Err(error) = startup::set_enabled(enabled)
        {
            self.error = Some(format!(
                "Other settings saved. Could not change Start with Windows. {error}"
            ));
            self.show();
        }
        self.sync_preferences();
        Ok(())
    }

    fn message(&mut self, message: &str) -> bool {
        let Ok(mut command) = serde_json::from_str::<Value>(message) else {
            return true;
        };
        match command["type"].as_str() {
            Some("ready") => {
                self.ready = true;
                self.settings();
                self.outputs();
                self.update_status();
                if self.full_size.is_some() {
                    self.script("document.getElementById('compact').click()");
                }
                if let Some(icons) = &self.cached_icons {
                    self.script(&format!("window.cduckPanel.update({{icons:{icons}}})"));
                }
                if std::mem::take(&mut self.open_updates) {
                    self.script("window.cduckShowUpdates()");
                } else if std::mem::take(&mut self.first_launch) {
                    self.script("window.cduckSetup()");
                } else if self.whats_new {
                    self.script("window.cduckWhatsNew()");
                }
            }
            Some("dismissNews") if self.whats_new => {
                self.whats_new = false;
                if let Err(e) =
                    config::state_dir().and_then(|dir| crate::upgrade::acknowledge(&dir))
                {
                    self.error = Some(format!("Could not remember that you read What's new. {e}"));
                }
            }
            Some("readNotice") => {
                use base64::prelude::*;
                let key = &command["key"];
                let bytes: &[u8] = match key.as_str() {
                    Some("gpl") => include_bytes!(concat!(env!("OUT_DIR"), "/gpl.z")),
                    Some("exception") => include_bytes!(concat!(env!("OUT_DIR"), "/exception.z")),
                    Some("third") => include_bytes!(concat!(env!("OUT_DIR"), "/third.z")),
                    Some("rust") => include_bytes!(concat!(env!("OUT_DIR"), "/rust.z")),
                    _ => return true,
                };
                self.script(&format!(
                    "window.cduckNotice?.({key}, '{}')",
                    BASE64_STANDARD.encode(bytes)
                ));
            }
            Some("diagnostics" | "clearDiagnostics" | "recovery" | "restoreVolume") => {
                self.send(message)
            }
            Some("compact") => self.set_compact(command["active"] == true),
            Some("cancelImport") => self.pending_profile = None,
            Some("discardCueDraft") => self.cues.discard(),
            Some(action @ ("importProfile" | "exportProfile" | "addProfile")) => {
                let result = self
                    .profile_action(action)
                    .unwrap_or_else(|error| json!({"error":error}));
                self.script(&format!("window.cduckProfileResult({result})"));
            }
            Some("exportDiagnostics") => {
                let result = report::save(HWND(self.window.hwnd() as _), &self.worker.frame());
                self.script(&format!(
                    "window.cduckDiagnostics.exported({})",
                    json!(result)
                ));
            }
            Some("checkUpdates") => {
                self.updater.check();
                self.update_status();
            }
            Some("downloadUpdate") => {
                self.updater.download();
                self.update_status();
            }
            Some("installUpdate") => {
                if self.updater.install() {
                    return false;
                }
                self.update_status();
            }
            Some(page @ ("releasePage" | "projectPage")) => {
                // SAFETY: These addresses are fixed. IPC supplies no URL.
                unsafe {
                    ShellExecuteW(
                        Some(HWND(self.window.hwnd() as _)),
                        w!("open"),
                        if page == "projectPage" {
                            w!("https://github.com/joshricker/cDuck")
                        } else {
                            w!("https://github.com/joshricker/cDuck/releases/latest")
                        },
                        None,
                        None,
                        SW_SHOWNORMAL,
                    );
                }
            }
            Some("preferences") => {
                self.cues.discard();
                // Read the actual shortcut each time Settings opens. The user
                // may have removed it or moved the executable between launches.
                let mut state = startup::status();
                state["warnings"] = self.cues.file_warnings(&self.worker.settings.custom_sounds);
                self.script(&format!("window.cduckPreferences({state})"));
            }
            Some("save") => {
                let preferences = command["preferences"] == true;
                let startup = if preferences {
                    command["startWithWindows"].as_bool()
                } else {
                    None
                };
                let result = self.save(command["settings"].take(), startup);
                if preferences {
                    let error = json!(result.as_ref().err());
                    self.script(&format!("window.cduckPreferenceSaved({error})"));
                    if result.is_ok() {
                        self.settings();
                    }
                } else if let Err(error) = result {
                    self.error = Some(error);
                    self.settings();
                    self.show();
                }
            }
            Some("previewIndicator") => {
                self.indicator_sample = None;
                self.indicator_error = None;
                if self.foreground
                    && let Ok(mut sample) = serde_json::from_value::<IndicatorSample>(command)
                {
                    sample.style = sample.style.normalized();
                    let image = sample.image(self.worker.settings.profile().reduction as u8);
                    self.script(&format!(
                        "window.cduckIndicatorPreview?.({}, {})",
                        sample.id,
                        json!(image)
                    ));
                    if sample.screen {
                        self.status = Status::default();
                        let duration = if sample.confirmation.is_some() {
                            Duration::from_millis(sample.style.confirmation_ms.into())
                        } else {
                            IndicatorSample::DURATION
                        };
                        self.indicator_sample = Some((sample, Instant::now() + duration));
                    }
                }
            }
            Some("stopIndicatorPreview") => self.indicator_sample = None,
            Some("chooseCue") => {
                if let Some(enabled) = command["enabled"].as_bool() {
                    let owner = HWND(self.window.hwnd() as _);
                    let result = crate::file_dialog::sound(owner, enabled).and_then(|path| {
                        if let Some(file) = &path {
                            self.cues.pick(enabled, file.clone())?;
                        }
                        Ok(path)
                    });
                    let reply = match result {
                        Ok(path) => json!({"enabled":enabled, "path":path}),
                        Err(error) => json!({"enabled":enabled, "error":error}),
                    };
                    self.script(&format!("window.cduckCueChosen?.({reply})"));
                }
            }
            Some("stopCue") => self.cues.stop_preview(),
            Some("previewCue") => {
                if let Some(enabled) = command["enabled"].as_bool() {
                    // Preview the unsaved choice without changing the active hotkey.
                    let result = serde_json::from_value(command["style"].take())
                        .map_err(|_| "Choose a sound style to preview.")
                        .and_then(|style| {
                            self.cues.preview(
                                style,
                                enabled,
                                command["path"].as_str().map(std::path::Path::new),
                                command["volume"].as_u64().unwrap_or(100).min(100) as u8,
                            )
                        });
                    let id = command["id"].as_u64().unwrap_or_default();
                    let duration = result.unwrap_or_default().as_millis();
                    let error = json!(result.err());
                    self.script(&format!(
                        "window.cduckCueResult?.({error}, {duration}, {id})"
                    ));
                }
            }
            Some("capture") => self.capture(command["active"] == true),
            Some("enable" | "test") => self.send(message),
            Some("tray") => self.window.set_visible(false),
            Some("quit") => return false,
            _ => {}
        }
        true
    }

    fn tick(&mut self, activation: &Activation) -> bool {
        if self.fit_pending {
            self.fit_pending = false;
            display::fit(&self.window);
        }
        self.sync_outputs();
        if self.updater.tick(self.worker.settings.updates) {
            self.update_status();
        }
        if self.capturing && (!self.window.is_visible() || self.window.is_minimized()) {
            self.capture(false);
        }
        if self.worker.settings.minimize_to_tray
            && self.window.is_minimized()
            && self.window.is_visible()
        {
            self.window.set_visible(false);
        }
        if activation.requested() {
            self.show();
        }
        for event in TrayIconEvent::receiver().try_iter() {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                self.show();
            }
        }
        for event in MenuEvent::receiver().try_iter() {
            if event.id() == self.tray.open.id() {
                self.show();
            } else if event.id() == self.tray.toggle.id() {
                self.toggle();
            } else if event.id() == self.tray.updates.id() {
                self.show();
                if self.ready {
                    self.script("window.cduckShowUpdates()");
                } else {
                    self.open_updates = self.view.is_some();
                }
            } else if let Some(index) = self.tray.choices.iter().position(|p| p.id() == event.id())
            {
                self.switch_profile(index);
            } else if event.id() == self.tray.quit.id() {
                return false;
            }
        }
        for event in GlobalHotKeyEvent::receiver().try_iter() {
            if self
                .tray
                .shortcut
                .as_ref()
                .is_some_and(|key| key.matches(&event))
            {
                let previous = self.worker.enabled;
                self.toggle();
                self.status.changed(
                    previous,
                    self.worker.enabled,
                    StatusSource::Hotkey,
                    &self.worker.settings,
                    Instant::now(),
                );
                // This cue confirms the controller state, never an individual
                // duck, a UI switch, a tray click or push-to-talk activity.
                if self.worker.enabled != previous {
                    self.cues.stop_preview();
                    if self.ready && self.foreground {
                        self.script("window.cduckCueResult?.(null, 0)");
                    }
                    let settings = &self.worker.settings;
                    if settings.toggle_sounds
                        && let Err(error) = self.cues.toggle(
                            settings.sound_style,
                            self.worker.enabled,
                            settings.sound_volume,
                        )
                    {
                        self.error = Some(error.into());
                    }
                }
            }
        }
        self.sync_visibility();
        let activity = self.worker.activity();
        self.tray.indicate(&activity);
        let settings = &self.worker.settings;
        if self
            .indicator_sample
            .as_ref()
            .is_some_and(|(_, end)| Instant::now() >= *end)
        {
            self.indicator_sample = None;
        }
        if let Some(status) = self
            .status
            .current(self.worker.enabled, settings, Instant::now())
        {
            self.indicator_error = status
                .draw(&mut self.overlay, settings.accent, settings.indicator)
                .err();
            if self.indicator_error.is_some() {
                self.status = Status::default();
            }
        } else if let Some((sample, _)) = &self.indicator_sample {
            let result = if let Some(status) = sample.confirmation {
                status.draw(&mut self.overlay, sample.accent, sample.style)
            } else {
                let demo = (
                    true,
                    IndicatorSample::SOURCE.into(),
                    settings.profile().reduction as u8,
                );
                self.overlay
                    .update(true, &demo, sample.accent.rgb(), sample.style)
            };
            if let Err(error) = result {
                self.indicator_sample = None;
                self.script(&format!("window.cduckIndicatorError?.({})", json!(error)));
            }
        } else if self.indicator_error.is_none() || !settings.show_indicator || !activity.0 {
            // Retry on the next duck, without repeating a failed draw every tick.
            self.indicator_error = self
                .overlay
                .update(
                    settings.show_indicator && settings.indicator_events.activity,
                    &activity,
                    settings.accent.rgb(),
                    settings.indicator,
                )
                .err();
        }
        if self.ready && self.foreground {
            let mut frame = self.worker.frame();
            if let Some(icons) = self.worker.icons.updates() {
                self.cached_icons = Some(icons.clone());
                frame["icons"] = icons;
            }
            for error in [
                &self.error,
                &self.tray.shortcut_error,
                &self.indicator_error,
            ]
            .into_iter()
            .flatten()
            {
                let existing = frame["error"].as_str().unwrap_or_default();
                frame["error"] = format!("{existing} {error}").trim().into();
            }
            self.script(&format!("window.cduckFrame({frame})"));
        }
        true
    }
}

pub fn run() -> Result<(), Box<dyn Error>> {
    updates::wait_for_previous()?;
    let Some(activation) = Activation::claim("Local\\cDuck.Desktop.Activate")? else {
        return Ok(());
    };
    let mut events = EventLoopBuilder::<DesktopEvent>::with_user_event()
        .with_theme(Some(Theme::Dark))
        .build();
    let proxy = events.create_proxy();
    let dir = config::state_dir()?;
    let first_launch = !dir.join("settings.json").try_exists()?;
    let worker = worker::start()?;
    let whats_new = crate::upgrade::prepare(&dir).map_err(|e| {
        format!("Could not prepare the settings backup in {}. Check free space and folder permissions.\n\n{e}", dir.display())
    })?;
    let mut cues = cue::Library::default();
    cues.sync(&worker.settings);
    let tray = Tray::new(&worker)?;
    let window = WindowBuilder::new()
        .with_title(concat!("cDuck v", env!("CARGO_PKG_VERSION")))
        .with_theme(Some(Theme::Dark))
        .with_background_color(BACKGROUND)
        .with_window_icon(Some(Icon::from_rgba(ICON.to_vec(), 64, 64)?))
        .with_inner_size(LogicalSize::new(1080., 746.))
        .with_min_inner_size(display::MIN_SIZE)
        .with_visible(false)
        .build(&events)?;
    let context = WebContext::new(Some(crate::config::state_dir()?.join("WebView2")));
    let mut app = Desktop {
        worker,
        cues,
        updater: updates::Updater::new(),
        tray,
        overlay: overlay::Overlay::default(),
        status: Status::default(),
        indicator_sample: None,
        indicator_error: None,
        view: None,
        hidden_since: None,
        safe_to_unload: false,
        cached_icons: None,
        context,
        proxy,
        foreground: true,
        open_updates: false,
        window,
        ready: false,
        first_launch,
        whats_new,
        pending_profile: None,
        full_size: None,
        fit_pending: false,
        capturing: false,
        error: None,
    };
    // Drop the subclass before the native window and worker.
    let power = power::Notifications::install(HWND(app.window.hwnd() as _), app.worker.power());
    if power.is_none() {
        app.error = Some("Windows sleep notifications are unavailable. cDuck will check for returning devices automatically.".into());
    }
    app.sync_preferences();
    if app.worker.settings.start_minimized {
        app.sync_visibility();
    } else {
        app.ensure_view().map_err(|e| format!("Could not load the window. Check the Microsoft Edge WebView2 Runtime, then reopen cDuck.\n\n{e}"))?;
        app.show();
    }
    let mut next = Instant::now();
    // run_return lets Worker::drop restore volumes and join its audio thread
    // before the process exits, including when Quit comes from the tray.
    events.run_return(|event, _, flow| {
        let keep_running = match event {
            Event::UserEvent(DesktopEvent::Ipc(message)) => app.message(&message),
            Event::UserEvent(DesktopEvent::CanUnload(when)) => {
                app.safe_to_unload = app.hidden_since == Some(when);
                true
            }
            Event::WindowEvent {
                event: WindowEvent::ScaleFactorChanged { .. },
                ..
            } => {
                // Wait for Windows to apply its suggested size before fitting.
                app.fit_pending = true;
                true
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if app.worker.settings.close_to_tray {
                    app.window.set_visible(false);
                    app.sync_visibility();
                }
                app.worker.settings.close_to_tray
            }
            Event::WindowEvent {
                event: WindowEvent::Destroyed,
                ..
            } => false,
            Event::MainEventsCleared if Instant::now() >= next => {
                next = Instant::now() + Duration::from_millis(100);
                app.tick(&activation)
            }
            _ => true,
        };
        *flow = if keep_running {
            ControlFlow::WaitUntil(next)
        } else {
            ControlFlow::Exit
        };
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_samples_use_explicit_states_and_keep_the_original_preview() {
        let mut command = json!({"id":1, "accent":"gold", "style":{}, "screen":true});
        let sample = |cmd: &Value| {
            serde_json::from_value::<IndicatorSample>(cmd.clone())
                .unwrap()
                .image(80)
                .unwrap()
        };
        let original = sample(&command);
        command["confirmation"] = Value::Null;
        assert_eq!(sample(&command), original);
        let mut seen = std::collections::HashSet::from([original]);
        for source in ["hotkey", "output"] {
            for enabled in [true, false] {
                command["confirmation"] = json!({"source":source, "enabled":enabled});
                assert!(seen.insert(sample(&command)));
            }
        }
    }

    #[test]
    fn status_confirms_real_changes_and_only_the_latest_state_for_two_seconds() {
        let mut status = Status::default();
        let mut settings = Settings::default();
        let now = Instant::now();
        status.changed(false, true, StatusSource::Hotkey, &settings, now);
        assert!(status.current(true, &settings, now).is_none());
        settings.show_indicator = true;
        settings.indicator_events.activity = false;
        settings.toggle_sounds = false;
        status.changed(true, true, StatusSource::Output, &settings, now);
        assert!(status.current(true, &settings, now).is_none());
        status.changed(true, false, StatusSource::Output, &settings, now);
        let first = status.current(false, &settings, now).unwrap();
        assert!(!first.enabled);
        assert_eq!(first.label(), "Output switch");
        let next = now + Duration::from_secs(1);
        status.changed(false, true, StatusSource::Hotkey, &settings, next);
        let last = status
            .current(true, &settings, now + Duration::from_secs(2))
            .unwrap();
        assert!(last.enabled);
        assert_eq!(last.label(), "Hotkey");
        status.changed(
            true,
            true,
            StatusSource::Output,
            &settings,
            next + Duration::from_millis(50),
        );
        assert!(
            status
                .current(true, &settings, next + Duration::from_secs(2))
                .is_none()
        );
    }

    #[test]
    fn hotkey_and_output_use_the_selected_confirmation_duration() {
        let mut settings = Settings {
            show_indicator: true,
            ..Settings::default()
        };
        for (source, millis) in [(StatusSource::Hotkey, 500), (StatusSource::Output, 10_000)] {
            settings.indicator.confirmation_ms = millis;
            let mut status = Status::default();
            let now = Instant::now();
            status.changed(false, true, source, &settings, now);
            let end = now + Duration::from_millis(millis.into());
            assert!(
                status
                    .current(true, &settings, end - Duration::from_millis(1))
                    .is_some()
            );
            assert!(status.current(true, &settings, end).is_none());
        }
    }

    #[test]
    fn disabled_sources_and_manual_overrides_cannot_leave_stale_confirmations() {
        let mut status = Status::default();
        let mut settings = Settings {
            show_indicator: true,
            ..Settings::default()
        };
        let now = Instant::now();
        settings.indicator_events.hotkey = false;
        status.changed(true, false, StatusSource::Hotkey, &settings, now);
        assert!(status.current(false, &settings, now).is_none());
        status.changed(false, true, StatusSource::Output, &settings, now);
        assert!(status.current(true, &settings, now).is_some());
        assert!(status.current(false, &settings, now).is_none());
        assert!(status.current(true, &settings, now).is_none());
        settings.indicator_events.output = false;
        status.changed(true, false, StatusSource::Output, &settings, now);
        assert!(status.current(false, &settings, now).is_none());
        settings.indicator_events.hotkey = true;
        status.changed(false, true, StatusSource::Hotkey, &settings, now);
        settings.show_indicator = false;
        assert!(status.current(true, &settings, now).is_none());
    }

    #[test]
    fn second_launch_signals_the_existing_desktop_once() {
        let name = format!("Local\\cDuck.Test.{}", std::process::id());
        let first = Activation::claim(&name).unwrap().unwrap();
        assert!(!first.requested());
        assert!(Activation::claim(&name).unwrap().is_none());
        assert!(first.requested());
        assert!(!first.requested());
        drop(first);
        assert!(Activation::claim(&name).unwrap().is_some());
    }

    #[test]
    fn webview_is_self_contained() {
        let html = document();
        assert!(html.contains("data:image/svg+xml;base64,"));
        assert!(html.contains("<style>") && html.contains("<script>"));
        assert!(html.contains("default-src 'none'"));
        assert!(!html.contains("src=\"app.js\"") && !html.contains("href=\"style.css\""));
        assert!(
            html.contains("window.cduckDiagnostics =") && html.contains("window.cduckUpdate =")
        );
        assert!(
            !html.contains("src=\"diagnostics.js\"") && !html.contains("href=\"diagnostics.css\"")
        );
        assert!(!html.contains("src=\"desktop.js\"") && !html.contains("href=\"desktop.css\""));
        assert!(!html.contains("src=\"indicator.js\"") && !html.contains("href=\"indicator.css\""));
        assert!(html.contains("window.cduckIndicatorPreview"));
        assert!(!html.contains("src=\"about.js\"") && !html.contains("href=\"about.css\""));
        assert!(html.contains("window.cduckNotice =") && html.contains("window.cduckWhatsNew ="));
        assert!(html.contains("window.cduckProfileResult") && html.contains("window.cduckSetup"));
        assert!(html.len() < 2 * 1024 * 1024);
    }
}
