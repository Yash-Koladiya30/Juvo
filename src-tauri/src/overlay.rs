//! Juvo's overlay: one see-through window over the main display that never
//! takes a click and is left out of screen captures. It draws the Focus
//! Halo, Teach marks and the Progress Ribbon (see `src/overlay.ts`).

use juvo_core::platform::{
    Overlay, OverlayItem, OverlayScene, PlatformError, PlatformResult, Point,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "overlay";
const EVENT: &str = "overlay";

/// A scene with what the page needs to place it. Mirrors `OverlayScene` in
/// `src/overlay.ts`.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct PlacedScene {
    items: Vec<OverlayItem>,
    /// The window's top-left corner, in the scene's units.
    origin: Point,
    /// Scene units per CSS pixel.
    scale: f64,
}

/// Juvo measures the screen in points on macOS and in physical pixels on
/// Windows; the window's position arrives in physical pixels on both.
fn placed(
    items: Vec<OverlayItem>,
    window_at: (f64, f64),
    scale_factor: f64,
    physical_units: bool,
) -> PlacedScene {
    let factor = if scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    if physical_units {
        PlacedScene {
            items,
            origin: Point::new(window_at.0, window_at.1),
            scale: factor,
        }
    } else {
        PlacedScene {
            items,
            origin: Point::new(window_at.0 / factor, window_at.1 / factor),
            scale: 1.0,
        }
    }
}

/// Opens the overlay window over the main display. Call on the main thread.
pub fn open(app: &AppHandle) -> tauri::Result<()> {
    let Some(monitor) = app.primary_monitor()? else {
        return Ok(());
    };
    let factor = monitor.scale_factor();
    let (at, size) = (
        monitor.position().to_logical::<f64>(factor),
        monitor.size().to_logical::<f64>(factor),
    );
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("overlay.html".into()))
        .title("Juvo overlay")
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible_on_all_workspaces(true)
        // Juvo must not see its own drawings when it looks at the screen.
        .content_protected(hidden_from_capture())
        .position(at.x, at.y)
        .inner_size(size.width, size.height)
        .build()?;
    window.set_ignore_cursor_events(true)
}

/// Sends scenes to the overlay window.
pub struct TauriOverlay {
    app: AppHandle,
}

impl TauriOverlay {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }

    fn send(&self, items: Vec<OverlayItem>) -> PlatformResult<()> {
        // Without the window there is nothing to draw on; steps still run.
        let Some(window) = self.app.get_webview_window(LABEL) else {
            return Ok(());
        };
        let at = window
            .outer_position()
            .map(|p| (f64::from(p.x), f64::from(p.y)))
            .unwrap_or((0.0, 0.0));
        let scene = placed(
            items,
            at,
            window.scale_factor().unwrap_or(1.0),
            cfg!(target_os = "windows"),
        );
        self.app
            .emit_to(LABEL, EVENT, scene)
            .map_err(|_| PlatformError::Os("could not draw on the overlay".into()))
    }
}

impl Overlay for TauriOverlay {
    fn show_overlay(&self, scene: &OverlayScene) -> PlatformResult<()> {
        self.send(scene.items.clone())
    }

    fn clear_overlay(&self) -> PlatformResult<()> {
        self.send(Vec::new())
    }
}

/// Juvo's own windows (the bar, the drawings) are left out of screen
/// captures, so Juvo never reads itself. A development build started with
/// `JUVO_SHOW_IN_CAPTURE=1` shows them, so the app can be checked from
/// screenshots; a release build always hides them.
pub fn hidden_from_capture() -> bool {
    !(cfg!(debug_assertions) && std::env::var_os("JUVO_SHOW_IN_CAPTURE").is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use juvo_core::platform::Rect;

    fn halo() -> Vec<OverlayItem> {
        vec![OverlayItem::Halo {
            rect: Rect::new(10.0, 20.0, 30.0, 40.0),
        }]
    }

    #[test]
    fn points_on_macos_physical_pixels_on_windows() {
        // A window at physical (200, 100) on a 2× display.
        let mac = placed(halo(), (200.0, 100.0), 2.0, false);
        assert_eq!((mac.origin, mac.scale), (Point::new(100.0, 50.0), 1.0));
        let win = placed(halo(), (200.0, 100.0), 2.0, true);
        assert_eq!((win.origin, win.scale), (Point::new(200.0, 100.0), 2.0));
        assert_eq!(placed(halo(), (0.0, 0.0), 0.0, true).scale, 1.0);
    }

    #[test]
    fn the_page_gets_the_shape_it_expects() {
        let json = serde_json::to_string(&placed(halo(), (0.0, 0.0), 1.0, false)).unwrap();
        assert_eq!(
            json,
            r#"{"items":[{"kind":"halo","rect":{"x":10.0,"y":20.0,"width":30.0,"height":40.0}}],"origin":{"x":0.0,"y":0.0},"scale":1.0}"#
        );
    }
}
