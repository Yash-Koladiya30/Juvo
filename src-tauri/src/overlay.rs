//! Juvo's overlay: one see-through window over the main display that never
//! takes a click and is left out of screen captures. It draws the Focus
//! Halo, Teach marks, the Progress Ribbon and the Spark (see
//! `src/overlay.ts`, `src/spark.ts`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use juvo_core::platform::{
    pointer_location, Overlay, OverlayItem, OverlayScene, PlatformError, PlatformResult, Point,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "overlay";
const EVENT: &str = "overlay";
const POINTER_EVENT: &str = "pointer";
/// About one screen refresh: smooth to the eye, and nothing is sent while
/// the mouse is still.
const POINTER_TICK: Duration = Duration::from_millis(16);
/// How often the overlay window's place is looked up again.
const GEOMETRY_TICKS: u32 = 120;
/// The page is told again this often even when nothing moved, so a page
/// that (re)loaded after the last move still finds the pointer.
const RETELL: Duration = Duration::from_secs(1);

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

/// Where the pointer is on the overlay's page, in CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
struct PagePoint {
    x: f64,
    y: f64,
}

/// What the page is told: the pointer's place, or `null` when the Spark
/// should not ride along (switched off, or the pointer is on another
/// display).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
struct PointerUpdate {
    at: Option<PagePoint>,
}

/// The overlay window's place, as the page measures it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Page {
    origin: Point,
    /// Screen units per CSS pixel.
    scale: f64,
    width: f64,
    height: f64,
}

/// The pointer on the page, in whole pixels, or `None` off the page.
fn on_page(pointer: Point, page: Page) -> Option<PagePoint> {
    let scale = if page.scale > 0.0 { page.scale } else { 1.0 };
    let x = ((pointer.x - page.origin.x) / scale).round();
    let y = ((pointer.y - page.origin.y) / scale).round();
    (x >= 0.0 && y >= 0.0 && x < page.width && y < page.height).then_some(PagePoint { x, y })
}

fn page(app: &AppHandle) -> Option<Page> {
    let window = app.get_webview_window(LABEL)?;
    let at = window.outer_position().ok()?;
    let size = window.inner_size().ok()?;
    let factor = window.scale_factor().ok().filter(|f| *f > 0.0)?;
    let placed = placed(
        Vec::new(),
        (f64::from(at.x), f64::from(at.y)),
        factor,
        cfg!(target_os = "windows"),
    );
    Some(Page {
        origin: placed.origin,
        scale: placed.scale,
        width: f64::from(size.width) / factor,
        height: f64::from(size.height) / factor,
    })
}

/// Whether the Spark rides beside the pointer; changed from Settings.
pub struct SparkFollow(Arc<AtomicBool>);

impl SparkFollow {
    pub fn set(&self, on: bool) {
        self.0.store(on, Ordering::SeqCst);
    }
}

/// Lets the Spark ride beside the user's pointer: reads where the pointer
/// is about 60 times a second and tells the overlay when it moved, and once
/// a second besides. The place is never kept, sent anywhere else or logged.
pub fn follow_pointer(app: &AppHandle, on: bool) {
    let flag = Arc::new(AtomicBool::new(on));
    app.manage(SparkFollow(flag.clone()));
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("juvo-pointer".into())
        .spawn(move || {
            // What the page was last told; `None` before the first word.
            let mut told: Option<Option<PagePoint>> = None;
            let mut told_at = std::time::Instant::now();
            let mut place = None;
            let mut tick = 0u32;
            loop {
                let now = if flag.load(Ordering::SeqCst) {
                    if place.is_none() || tick.is_multiple_of(GEOMETRY_TICKS) {
                        place = page(&app);
                    }
                    tick = tick.wrapping_add(1);
                    place.and_then(|p| pointer_location().and_then(|at| on_page(at, p)))
                } else {
                    None
                };
                if told != Some(now) || told_at.elapsed() >= RETELL {
                    let _ = app.emit_to(LABEL, POINTER_EVENT, PointerUpdate { at: now });
                    told = Some(now);
                    told_at = std::time::Instant::now();
                }
                std::thread::sleep(if flag.load(Ordering::SeqCst) {
                    POINTER_TICK
                } else {
                    Duration::from_millis(250)
                });
            }
        });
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
    fn the_pointer_is_placed_on_the_page_or_not_at_all() {
        let mac = Page {
            origin: Point::new(0.0, 0.0),
            scale: 1.0,
            width: 1470.0,
            height: 956.0,
        };
        assert_eq!(
            on_page(Point::new(100.4, 50.6), mac),
            Some(PagePoint { x: 100.0, y: 51.0 })
        );
        // On another display: the Spark does not ride along there.
        assert_eq!(on_page(Point::new(-20.0, 50.0), mac), None);
        assert_eq!(on_page(Point::new(1600.0, 50.0), mac), None);
        // Windows: physical pixels, a 2× display at (200, 100).
        let win = Page {
            origin: Point::new(200.0, 100.0),
            scale: 2.0,
            width: 960.0,
            height: 540.0,
        };
        assert_eq!(
            on_page(Point::new(400.0, 300.0), win),
            Some(PagePoint { x: 100.0, y: 100.0 })
        );
        assert_eq!(
            serde_json::to_string(&PointerUpdate { at: None }).unwrap(),
            r#"{"at":null}"#
        );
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
