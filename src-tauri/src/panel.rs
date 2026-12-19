//! Juvo's own panel under its icon in the menu bar (macOS) or the
//! notification area (Windows): what Juvo is doing, a field to ask, the
//! four modes, Stop, and the way to Setup, Skills, Activity and Settings.
//! Juvo draws it in its own light glass instead of the system's menu, and
//! it goes away when the user clicks anywhere else.
//!
//! This is also where the main window and the Dock icon are shown and
//! hidden: at start only while Setup still needs something, so after Setup
//! Juvo lives in the menu bar.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::window::{Effect, EffectState, EffectsBuilder};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Position, Rect, State, WebviewUrl,
    WebviewWindowBuilder, WindowEvent,
};

const LABEL: &str = "panel";
const MAIN: &str = "main";
/// Tells the panel's page it was opened, so it looks again and takes the keyboard.
const OPENED_EVENT: &str = "panel_opened";
/// Tells the main window which tab to show.
const TAB_EVENT: &str = "main_tab";
const TABS: [&str; 5] = ["Juvo", "Skills", "Activity", "Settings", "Setup"];
const WIDTH: f64 = 340.0;
const START_HEIGHT: f64 = 420.0;
const MIN_HEIGHT: f64 = 120.0;
const MAX_HEIGHT: f64 = 760.0;
/// Between the icon and the panel.
const GAP: f64 = 6.0;
/// From the screen's edges.
const MARGIN: f64 = 8.0;
/// A click on the icon that closed the panel (by taking its focus away)
/// must not open it again straight away.
const REOPEN_GUARD: Duration = Duration::from_millis(350);
/// If the main page has not said by then whether Setup needs the window,
/// it is shown anyway, so a page that failed to load is not invisible.
const READY_FALLBACK: Duration = Duration::from_secs(10);

/// Part of a screen in logical units.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Debug, Default)]
struct Inner {
    /// The icon and its screen when the panel was last opened.
    icon: Option<(Area, Area)>,
    height: Option<f64>,
    hidden_at: Option<Instant>,
    main_ready: bool,
}

/// Where the panel is and whether the main page has reported in.
#[derive(Debug, Default)]
pub struct Panel(Mutex<Inner>);

impl Panel {
    fn with<T>(&self, f: impl FnOnce(&mut Inner) -> T) -> T {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
struct Opened {
    /// Setup has just been finished: say that Juvo lives here now.
    welcome: bool,
}

/// Where the panel goes: centred on the icon, below it when the icon is in
/// the top half of its screen (the macOS menu bar) and above it otherwise
/// (a Windows taskbar), and always inside the screen.
fn place(icon: Area, screen: Area, height: f64) -> (f64, f64) {
    let centre = icon.x + icon.width / 2.0;
    let right_most = screen.x + screen.width - MARGIN - WIDTH;
    let x = (centre - WIDTH / 2.0)
        .min(right_most)
        .max(screen.x + MARGIN);
    let below = icon.y + icon.height / 2.0 < screen.y + screen.height / 2.0;
    let y = if below {
        icon.y + icon.height + GAP
    } else {
        icon.y - GAP - height
    };
    let bottom_most = screen.y + screen.height - MARGIN - height;
    (x, y.min(bottom_most).max(screen.y + MARGIN))
}

/// Where the icon usually is when the system cannot say: the top right on
/// macOS, the bottom right on Windows.
fn usual_icon(screen: Area) -> Area {
    let size = 24.0;
    let x = screen.x + screen.width - 120.0;
    let y = if cfg!(target_os = "macos") {
        screen.y
    } else {
        screen.y + screen.height - 40.0
    };
    Area {
        x,
        y,
        width: size,
        height: size,
    }
}

fn height(asked: f64) -> f64 {
    if asked.is_finite() {
        asked.clamp(MIN_HEIGHT, MAX_HEIGHT)
    } else {
        START_HEIGHT
    }
}

/// A tab the main window has, or `None`.
fn tab(name: &str) -> Option<&'static str> {
    TABS.iter().copied().find(|t| *t == name)
}

fn screen_of(monitor: &tauri::Monitor) -> Area {
    let factor = monitor.scale_factor();
    let at = monitor.position().to_logical::<f64>(factor);
    let size = monitor.size().to_logical::<f64>(factor);
    Area {
        x: at.x,
        y: at.y,
        width: size.width,
        height: size.height,
    }
}

/// The icon and its screen in logical units, from what the system reported.
fn icon_and_screen(app: &AppHandle, rect: Option<Rect>) -> Option<(Area, Area)> {
    let monitors = app.available_monitors().ok()?;
    let Some(rect) = rect else {
        let main = app.primary_monitor().ok().flatten()?;
        let screen = screen_of(&main);
        return Some((usual_icon(screen), screen));
    };
    let (px, py) = match rect.position {
        Position::Physical(p) => (f64::from(p.x), f64::from(p.y)),
        Position::Logical(p) => (p.x, p.y),
    };
    let monitor = monitors
        .iter()
        .find(|m| {
            let (at, size) = (m.position(), m.size());
            px >= f64::from(at.x)
                && py >= f64::from(at.y)
                && px < f64::from(at.x) + f64::from(size.width)
                && py < f64::from(at.y) + f64::from(size.height)
        })
        .or_else(|| monitors.first())?;
    let factor = monitor.scale_factor();
    let at = rect.position.to_logical::<f64>(factor);
    let size = rect.size.to_logical::<f64>(factor);
    let icon = Area {
        x: at.x,
        y: at.y,
        width: size.width,
        height: size.height,
    };
    Some((icon, screen_of(monitor)))
}

/// Creates the panel's window, hidden. Call on the main thread.
pub fn open(app: &AppHandle) -> tauri::Result<()> {
    // A light material: Juvo is a light app whatever the system's theme.
    let glass = if cfg!(target_os = "macos") {
        Effect::Popover
    } else {
        Effect::Acrylic
    };
    let effects = EffectsBuilder::new()
        .effect(glass)
        .state(EffectState::Active)
        .radius(16.0)
        .build();
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("panel.html".into()))
        .title("Juvo")
        .theme(Some(tauri::Theme::Light))
        .transparent(true)
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .visible_on_all_workspaces(true)
        .content_protected(crate::overlay::hidden_from_capture())
        .effects(effects)
        .inner_size(WIDTH, START_HEIGHT)
        .build()?;
    let handle = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            hide(&handle);
        }
    });
    Ok(())
}

fn hide(app: &AppHandle) {
    if let Some(panel) = app.get_webview_window(LABEL) {
        if panel.is_visible().unwrap_or(false) {
            let _ = panel.hide();
            app.state::<Panel>()
                .with(|p| p.hidden_at = Some(Instant::now()));
        }
    }
}

/// Puts the panel where it belongs for its current height.
fn arrange(app: &AppHandle, panel: &tauri::WebviewWindow) {
    let (icon, asked) = app.state::<Panel>().with(|p| (p.icon, p.height));
    let height = height(asked.unwrap_or(START_HEIGHT));
    let _ = panel.set_size(LogicalSize::new(WIDTH, height));
    if let Some((icon, screen)) = icon {
        let (x, y) = place(icon, screen, height);
        // macOS grows a window from its bottom edge: place it after sizing.
        let _ = panel.set_position(LogicalPosition::new(x, y));
    }
}

fn show_at(app: &AppHandle, rect: Option<Rect>, welcome: bool) {
    let Some(panel) = app.get_webview_window(LABEL) else {
        // Without the panel the main window is the way in.
        show_main(app, None);
        return;
    };
    let icon = icon_and_screen(app, rect);
    app.state::<Panel>().with(|p| p.icon = icon);
    arrange(app, &panel);
    let _ = panel.show();
    let _ = panel.set_focus();
    let _ = app.emit_to(LABEL, OPENED_EVENT, Opened { welcome });
}

/// A click on the icon: opens the panel under it, or closes it.
pub fn toggle(app: &AppHandle, rect: Rect) {
    let open = app
        .get_webview_window(LABEL)
        .is_some_and(|p| p.is_visible().unwrap_or(false));
    if open {
        hide(app);
        return;
    }
    let just_closed = app
        .state::<Panel>()
        .with(|p| p.hidden_at.is_some_and(|at| at.elapsed() < REOPEN_GUARD));
    if !just_closed {
        show_at(app, Some(rect), false);
    }
}

/// Shows or hides the Dock icon with the main window (macOS).
fn dock(app: &AppHandle, shown: bool) {
    #[cfg(target_os = "macos")]
    {
        let policy = if shown {
            tauri::ActivationPolicy::Regular
        } else {
            tauri::ActivationPolicy::Accessory
        };
        let _ = app.set_activation_policy(policy);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, shown);
}

/// Opens Juvo's main window, on `tab` if given, with its Dock icon.
pub fn show_main(app: &AppHandle, tab: Option<&str>) {
    app.state::<Panel>().with(|p| p.main_ready = true);
    dock(app, true);
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    if let Some(tab) = tab.and_then(self::tab) {
        let _ = app.emit_to(MAIN, TAB_EVENT, tab);
    }
}

fn hide_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.hide();
    }
    dock(app, false);
}

/// Juvo starts in the menu bar: the main window waits for its page to say
/// whether Setup needs it (`main_ready`). Closing it only hides it.
pub fn install_main(app: &AppHandle) {
    dock(app, false);
    if let Some(main) = app.get_webview_window(MAIN) {
        let handle = app.clone();
        main.on_window_event(move |event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                hide_main(&handle);
            }
        });
    }
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(READY_FALLBACK);
        let heard = handle.state::<Panel>().with(|p| p.main_ready);
        if !heard {
            let main = handle.clone();
            let _ = handle.run_on_main_thread(move || show_main(&main, None));
        }
    });
}

/// The main page has loaded: it shows itself only while Setup needs something.
#[tauri::command]
pub fn main_ready(app: AppHandle, panel: State<'_, Panel>, show: bool) {
    panel.with(|p| p.main_ready = true);
    if show {
        show_main(&app, None);
    }
}

/// "Done" on the last Setup step: the main window goes and the panel opens
/// under the icon, so the user sees where Juvo lives from now on.
#[tauri::command]
pub async fn setup_done(app: AppHandle) {
    let rect = app
        .tray_by_id(crate::tray::ID)
        .and_then(|tray| tray.rect().ok().flatten());
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        hide_main(&handle);
        show_at(&handle, rect, true);
    });
}

#[tauri::command]
pub fn panel_hide(app: AppHandle) {
    hide(&app);
}

/// Makes the window as tall as the panel, keeping it by the icon.
#[tauri::command]
pub fn panel_resize(app: AppHandle, panel: State<'_, Panel>, height: f64) {
    panel.with(|p| p.height = Some(self::height(height)));
    if let Some(window) = app.get_webview_window(LABEL) {
        arrange(&app, &window);
    }
}

/// Opens the main window on one of its tabs.
#[tauri::command]
pub fn panel_open_main(app: AppHandle, tab: String) {
    hide(&app);
    show_main(&app, Some(&tab));
}

/// Quits Juvo, letting go of anything it holds first.
#[tauri::command]
pub fn panel_quit(app: AppHandle) {
    crate::brain::stop_task(app.state());
    app.exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAC: Area = Area {
        x: 0.0,
        y: 0.0,
        width: 1440.0,
        height: 900.0,
    };

    fn icon(x: f64, y: f64) -> Area {
        Area {
            x,
            y,
            width: 30.0,
            height: 24.0,
        }
    }

    #[test]
    fn opens_centred_under_an_icon_in_the_menu_bar() {
        assert_eq!(place(icon(1000.0, 0.0), MAC, 400.0), (845.0, 30.0));
    }

    #[test]
    fn stays_inside_the_screen_near_its_edges() {
        // Near the right edge: pulled in, not cut off.
        assert_eq!(place(icon(1420.0, 0.0), MAC, 400.0), (1092.0, 30.0));
        // Near the left edge.
        assert_eq!(place(icon(5.0, 0.0), MAC, 400.0), (8.0, 30.0));
        // Taller than the room below the icon: kept on the screen.
        assert_eq!(place(icon(1000.0, 0.0), MAC, 2000.0).1, 8.0);
        // A screen narrower than the panel: flush left.
        let narrow = Area {
            width: 300.0,
            ..MAC
        };
        assert_eq!(place(icon(100.0, 0.0), narrow, 200.0).0, 8.0);
    }

    #[test]
    fn opens_above_an_icon_on_a_taskbar_at_the_bottom() {
        let windows = Area {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let (x, y) = place(icon(1700.0, 1044.0), windows, 400.0);
        assert_eq!((x, y), (1545.0, 638.0));
    }

    #[test]
    fn works_on_a_screen_that_is_not_at_the_origin() {
        let left = Area {
            x: -1920.0,
            y: 120.0,
            width: 1920.0,
            height: 1080.0,
        };
        assert_eq!(place(icon(-300.0, 120.0), left, 300.0), (-455.0, 150.0));
    }

    #[test]
    fn without_the_icon_it_goes_where_the_icon_usually_is() {
        let at = usual_icon(MAC);
        assert!(at.x > MAC.width / 2.0);
        let (_, y) = place(at, MAC, 400.0);
        if cfg!(target_os = "macos") {
            assert_eq!(y, 30.0);
        } else {
            assert!(y + 400.0 <= MAC.height);
        }
    }

    #[test]
    fn the_height_stays_within_limits() {
        assert_eq!(height(300.0), 300.0);
        assert_eq!(height(1.0), MIN_HEIGHT);
        assert_eq!(height(9000.0), MAX_HEIGHT);
        assert_eq!(height(f64::NAN), START_HEIGHT);
    }

    #[test]
    fn only_tabs_the_main_window_has_are_opened() {
        for t in TABS {
            assert_eq!(tab(t), Some(t));
        }
        assert_eq!(tab("settings"), None);
        assert_eq!(tab(""), None);
        assert_eq!(tab("../index"), None);
    }
}
