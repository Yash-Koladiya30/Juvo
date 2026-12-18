//! The Juvo Bar's own window: a frosted strip at the top centre of the main
//! display, above other windows. It is hidden until Juvo has something to
//! show (the page decides, see `src/bar-window.ts`), is as tall as its
//! content, can be dragged, and remembers where it was put.

use juvo_core::settings::SettingsStore;
use tauri::window::{Effect, EffectState, EffectsBuilder};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindowBuilder,
};

const LABEL: &str = "bar";
/// Tells the page to put the cursor in the request field.
const TYPE_EVENT: &str = "bar_type";
const WIDTH: f64 = 720.0;
const START_HEIGHT: f64 = 76.0;
/// Below the macOS menu bar and clear of the screen's edge.
const TOP_GAP: f64 = 44.0;
const MIN_HEIGHT: f64 = 64.0;
const MAX_HEIGHT: f64 = 640.0;

/// A screen, in logical units: (x, y, width, height).
type Screen = (f64, f64, f64, f64);

/// Top centre of a screen.
fn top_centre(screen: Screen) -> (f64, f64) {
    let (x, y, width, _) = screen;
    (x + ((width - WIDTH) / 2.0).max(0.0), y + TOP_GAP)
}

/// Where the bar goes: the remembered place if enough of the bar would be
/// on some screen there (screens come and go), otherwise top centre of the
/// main one.
fn place(remembered: Option<(i32, i32)>, main: Screen, screens: &[Screen]) -> (f64, f64) {
    let reachable = |(px, py): (f64, f64)| {
        screens.iter().any(|&(x, y, w, h)| {
            px + WIDTH - 80.0 > x && px + 80.0 < x + w && py >= y && py + 40.0 < y + h
        })
    };
    remembered
        .map(|(x, y)| (f64::from(x), f64::from(y)))
        .filter(|at| reachable(*at))
        .unwrap_or_else(|| top_centre(main))
}

fn height(asked: f64) -> f64 {
    if asked.is_finite() {
        asked.clamp(MIN_HEIGHT, MAX_HEIGHT)
    } else {
        START_HEIGHT
    }
}

fn screen(monitor: &tauri::Monitor) -> Screen {
    let factor = monitor.scale_factor();
    let at = monitor.position().to_logical::<f64>(factor);
    let size = monitor.size().to_logical::<f64>(factor);
    (at.x, at.y, size.width, size.height)
}

/// Creates the bar's window, hidden. Call on the main thread.
pub fn open(app: &AppHandle, remembered: Option<(i32, i32)>) -> tauri::Result<()> {
    let Some(main) = app.primary_monitor()? else {
        return Ok(());
    };
    let screens: Vec<Screen> = app.available_monitors()?.iter().map(screen).collect();
    let (x, y) = place(remembered, screen(&main), &screens);
    // A light material: Juvo is a light app whatever the system's theme.
    let glass = if cfg!(target_os = "macos") {
        Effect::Popover
    } else {
        Effect::Acrylic
    };
    let effects = EffectsBuilder::new()
        .effect(glass)
        .state(EffectState::Active)
        .radius(18.0)
        .build();
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("bar.html".into()))
        .title("Juvo Bar")
        .theme(Some(tauri::Theme::Light))
        .transparent(true)
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .focused(false)
        .visible_on_all_workspaces(true)
        // Juvo must not see its own bar when it looks at the screen.
        .content_protected(crate::overlay::hidden_from_capture())
        .effects(effects)
        .position(x, y)
        .inner_size(WIDTH, START_HEIGHT)
        .build()?;
    Ok(())
}

/// Opens the bar for typing (a tap on the talk key). Without the bar's
/// window, the main window is shown instead.
pub fn open_for_typing(app: &AppHandle) {
    match app.get_webview_window(LABEL) {
        Some(bar) => {
            let _ = bar.show();
            let _ = bar.set_focus();
            let _ = app.emit_to(LABEL, TYPE_EVENT, ());
        }
        None => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }
    }
}

/// Shows the bar. It takes the keyboard only when the user is going to
/// type in it: while Juvo works, the app being worked in keeps the focus.
#[tauri::command]
pub fn bar_show(app: AppHandle, focus: bool) {
    if let Some(bar) = app.get_webview_window(LABEL) {
        if !bar.is_visible().unwrap_or(false) {
            let _ = bar.show();
        }
        if focus {
            let _ = bar.set_focus();
        }
    }
}

#[tauri::command]
pub fn bar_hide(app: AppHandle) {
    if let Some(bar) = app.get_webview_window(LABEL) {
        let _ = bar.hide();
    }
}

/// Makes the window as tall as the bar, so nothing invisible is in the way.
#[tauri::command]
pub fn bar_resize(app: AppHandle, height: f64) {
    if let Some(bar) = app.get_webview_window(LABEL) {
        // macOS grows a window upwards from its bottom edge, which would
        // push the bar off the top of the screen: put the top back.
        let top_left = bar.outer_position().ok();
        let _ = bar.set_size(LogicalSize::new(WIDTH, self::height(height)));
        if let Some(at) = top_left {
            let _ = bar.set_position(at);
        }
    }
}

/// Remembers where the user dragged the bar.
#[tauri::command]
pub fn bar_remember(app: AppHandle) {
    let Some(bar) = app.get_webview_window(LABEL) else {
        return;
    };
    let (Ok(at), Ok(factor)) = (bar.outer_position(), bar.scale_factor()) else {
        return;
    };
    let at: LogicalPosition<f64> = at.to_logical(factor);
    #[allow(clippy::cast_possible_truncation)]
    let at = (at.x.round() as i32, at.y.round() as i32);
    let Ok(dir) = app.path().app_config_dir() else {
        return;
    };
    let store = SettingsStore::new(dir);
    let Ok(loaded) = store.load() else { return };
    let mut settings = loaded.settings;
    if settings.ui.bar_position != Some(at) {
        settings.ui.bar_position = Some(at);
        let _ = store.save(&settings);
    }
}

/// Opens Juvo's main window (activity, settings, setup).
#[tauri::command]
pub fn bar_open_main(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Screen = (0.0, 0.0, 1440.0, 900.0);
    const SECOND: Screen = (1440.0, 0.0, 1920.0, 1080.0);

    #[test]
    fn starts_at_the_top_centre_of_the_main_screen() {
        assert_eq!(place(None, MAIN, &[MAIN]), (360.0, 44.0));
        // A screen narrower than the bar: flush left, not off the edge.
        assert_eq!(top_centre((0.0, 0.0, 600.0, 400.0)), (0.0, 44.0));
        // A main screen that is not at the origin.
        assert_eq!(
            top_centre((-1440.0, 100.0, 1440.0, 900.0)),
            (-1080.0, 144.0)
        );
    }

    #[test]
    fn goes_back_to_where_the_user_put_it() {
        assert_eq!(place(Some((100, 300)), MAIN, &[MAIN]), (100.0, 300.0));
        assert_eq!(
            place(Some((2000, 500)), MAIN, &[MAIN, SECOND]),
            (2000.0, 500.0)
        );
    }

    #[test]
    fn a_place_on_a_screen_that_is_gone_is_forgotten() {
        assert_eq!(place(Some((2000, 500)), MAIN, &[MAIN]), (360.0, 44.0));
        assert_eq!(place(Some((100, 5000)), MAIN, &[MAIN]), (360.0, 44.0));
        assert_eq!(place(Some((-5000, 10)), MAIN, &[MAIN]), (360.0, 44.0));
        // Mostly off the left edge, but enough is left to grab.
        assert_eq!(place(Some((-600, 100)), MAIN, &[MAIN]), (-600.0, 100.0));
        assert_eq!(place(Some((-700, 100)), MAIN, &[MAIN]), (360.0, 44.0));
    }

    #[test]
    fn the_height_stays_within_limits() {
        assert_eq!(height(120.0), 120.0);
        assert_eq!(height(1.0), MIN_HEIGHT);
        assert_eq!(height(9000.0), MAX_HEIGHT);
        assert_eq!(height(f64::NAN), START_HEIGHT);
    }
}
