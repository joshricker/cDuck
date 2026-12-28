// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

//! Desktop shell. The webview only renders state. Audio stays on the worker
//! thread even while the window is hidden, resized, or waiting for user input.

use crate::{
    report, startup, updates,
    worker::{self, Worker},
};
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    error::Error,
    time::{Duration, Instant},
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::{
        run_return::EventLoopExtRunReturn,
        windows::{EventLoopBuilderExtWindows, WindowExtWindows},
    },
    window::{Icon, Theme, Window, WindowBuilder},
};
use tray_icon::{
    MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, WAIT_OBJECT_0},
        System::Threading::{CreateEventW, SetEvent, WaitForSingleObject},
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{HSTRING, Owned, w},
};
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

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
    updates: MenuItem,
    quit: MenuItem,
    enabled: bool,
    shortcut: Option<GlobalHotKeyManager>,
    shortcut_error: Option<String>,
}

impl Tray {
    fn new(worker: &Worker) -> Result<Self, Box<dyn Error>> {
        let open = MenuItem::new("Open cDuck", true, None);
        let toggle = MenuItem::new("Toggle ducking", true, None);
        let updates = MenuItem::new("Updates…", true, None);
        let quit = MenuItem::new("Quit cDuck", true, None);
        let menu = Menu::with_items(&[
            &open,
            &toggle,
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
            updates,
            quit,
            enabled: !worker.enabled,
            shortcut: None,
            shortcut_error: None,
        };
        tray.set_enabled(worker.enabled);
        tray.set_shortcut(worker.settings.hotkey);
        Ok(tray)
    }

    fn set_enabled(&mut self, enabled: bool) {
        if enabled != self.enabled {
            self.enabled = enabled;
            let (text, tooltip) = if enabled {
                ("Pause ducking", "cDuck • Enabled")
            } else {
                ("Enable ducking", "cDuck • Paused")
            };
            self.toggle.set_text(text);
            let _ = self.icon.set_tooltip(Some(tooltip));
        }
    }

    fn set_shortcut(&mut self, enabled: bool) {
        self.shortcut_error = None;
        if !enabled {
            // The manager owns the hidden window that registered this hotkey.
            self.shortcut = None;
        } else if self.shortcut.is_none() {
            let key = HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyD);
            match GlobalHotKeyManager::new().and_then(|manager| {
                manager.register(key)?;
                Ok(manager)
            }) {
                Ok(manager) => self.shortcut = Some(manager),
                Err(error) => {
                    self.shortcut_error = Some(format!("Ctrl+Shift+D is unavailable. {error}"))
                }
            }
        }
    }
}

struct Desktop {
    worker: Worker,
    updater: updates::Updater,
    tray: Tray,
    view: WebView,
    window: Window,
    ready: bool,
    capturing: bool,
    error: Option<String>,
}

impl Desktop {
    fn update_status(&self) {
        let label = self
            .updater
            .offered()
            .map_or_else(|| "Updates…".to_owned(), |v| format!("Update to v{v}…"));
        self.tray.updates.set_text(label);
        if self.ready {
            let status = self.updater.snapshot();
            let _ = self
                .view
                .evaluate_script(&format!("window.cduckUpdate({status})"));
        }
    }

    fn show(&self) {
        self.window.set_minimized(false);
        self.window.set_visible(true);
        self.window.set_focus();
        let _ = self.view.focus();
    }

    fn toggle(&mut self) {
        let message = json!({"type":"enable", "enabled":!self.worker.enabled});
        self.send(&message.to_string());
    }

    fn settings(&self) {
        if let Ok(settings) = serde_json::to_string(&self.worker.settings) {
            let _ = self
                .view
                .evaluate_script(&format!("window.cduckSettings({settings})"));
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
        // Let the picker see Ctrl+Shift+D so it can explain the conflict
        // without also switching the user's mixer on or off.
        self.tray
            .set_shortcut(self.worker.settings.hotkey && !active);
        self.send(&json!({"type":"capture", "active":active}).to_string());
    }

    fn message(&mut self, message: &str) -> bool {
        let Ok(mut command) = serde_json::from_str::<Value>(message) else {
            return true;
        };
        match command["type"].as_str() {
            Some("ready") => {
                self.ready = true;
                self.settings();
                self.update_status();
            }
            Some("diagnostics" | "clearDiagnostics") => self.send(message),
            Some("exportDiagnostics") => {
                let result = report::save(HWND(self.window.hwnd() as _), &self.worker.frame());
                let _ = self.view.evaluate_script(&format!(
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
            Some("releasePage") => {
                // SAFETY: The native handler opens only this fixed HTTPS URL
                // when the user chooses Release notes. IPC supplies no URL.
                unsafe {
                    ShellExecuteW(
                        Some(HWND(self.window.hwnd() as _)),
                        w!("open"),
                        w!("https://github.com/joshricker/cDuck/releases/latest"),
                        None,
                        None,
                        SW_SHOWNORMAL,
                    );
                }
            }
            Some("preferences") => {
                // Read the actual shortcut each time Settings opens. The user
                // may have removed it or moved the executable between launches.
                let state = startup::status();
                let _ = self
                    .view
                    .evaluate_script(&format!("window.cduckPreferences({state})"));
            }
            Some("save") => {
                self.capture(false);
                // Only an explicit change in Settings touches the Startup folder.
                // No startup preference is serialized into audio profiles.
                let startup = command
                    .as_object_mut()
                    .and_then(|c| c.remove("startWithWindows"));
                if let Some(Value::Bool(enabled)) = startup {
                    self.send(&command.to_string());
                    if self.error.is_none()
                        && let Err(error) = startup::set_enabled(enabled)
                    {
                        self.error = Some(format!(
                            "Other settings saved. Could not change Start with Windows. {error}"
                        ));
                        self.show();
                    }
                } else {
                    self.send(message);
                }
                self.tray.set_shortcut(self.worker.settings.hotkey);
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
                let _ = self.view.evaluate_script("window.cduckShowUpdates()");
            } else if event.id() == self.tray.quit.id() {
                return false;
            }
        }
        for event in GlobalHotKeyEvent::receiver().try_iter() {
            if self.tray.shortcut.is_some() && event.state == HotKeyState::Pressed {
                self.toggle();
            }
        }
        if self.ready && self.window.is_visible() && !self.window.is_minimized() {
            let mut frame = self.worker.frame();
            for error in [&self.error, &self.tray.shortcut_error]
                .into_iter()
                .flatten()
            {
                let existing = frame["error"].as_str().unwrap_or_default();
                frame["error"] = format!("{existing} {error}").trim().into();
            }
            let _ = self
                .view
                .evaluate_script(&format!("window.cduckFrame({frame})"));
        }
        true
    }
}

pub fn run() -> Result<(), Box<dyn Error>> {
    updates::wait_for_previous()?;
    let Some(activation) = Activation::claim("Local\\cDuck.Desktop.Activate")? else {
        return Ok(());
    };
    let mut events = EventLoopBuilder::<String>::with_user_event()
        .with_theme(Some(Theme::Dark))
        .build();
    let proxy = events.create_proxy();
    let worker = worker::start()?;
    let tray = Tray::new(&worker)?;
    let window = WindowBuilder::new()
        .with_title(concat!("cDuck v", env!("CARGO_PKG_VERSION")))
        .with_theme(Some(Theme::Dark))
        .with_background_color(BACKGROUND)
        .with_window_icon(Some(Icon::from_rgba(ICON.to_vec(), 64, 64)?))
        .with_inner_size(LogicalSize::new(1080., 746.))
        .with_min_inner_size(LogicalSize::new(800., 600.))
        .with_visible(false)
        .build(&events)?;
    let mut context = WebContext::new(Some(crate::config::state_dir()?.join("WebView2")));
    let initial_navigation = Cell::new(true);
    let view = WebViewBuilder::new_with_web_context(&mut context)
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
            let _ = proxy.send_event(request.into_body());
        })
        .build(&window)?;
    let mut app = Desktop {
        worker,
        updater: updates::Updater::new(),
        tray,
        view,
        window,
        ready: false,
        capturing: false,
        error: None,
    };
    if !app.worker.settings.start_minimized {
        app.show();
    }
    let mut next = Instant::now();
    // run_return lets Worker::drop restore volumes and join its audio thread
    // before the process exits, including when Quit comes from the tray.
    events.run_return(|event, _, flow| {
        let keep_running = match event {
            Event::UserEvent(message) => app.message(&message),
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if app.worker.settings.close_to_tray {
                    app.window.set_visible(false);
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
        assert!(html.len() < 2 * 1024 * 1024);
    }
}
