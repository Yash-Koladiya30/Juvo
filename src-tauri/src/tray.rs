//! Juvo's icon in the menu bar (macOS) or the notification area (Windows):
//! always there while Juvo runs. A click opens Juvo's own panel under it
//! (see `panel`), not the system's menu.

use tauri::tray::{MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::AppHandle;

/// The icon's id, to find it again (for where the panel goes).
pub const ID: &str = "juvo";

/// Adds the icon. Call on the main thread, after the panel's window exists.
pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let mut tray = TrayIconBuilder::with_id(ID)
        .tooltip("Juvo")
        .on_tray_icon_event(|tray, event| {
            // Either button opens the panel, once, when it is let go.
            if let TrayIconEvent::Click {
                rect,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                crate::panel::toggle(tray.app_handle(), rect);
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}
