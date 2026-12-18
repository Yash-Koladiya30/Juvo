//! Juvo's icon in the menu bar (macOS) or the notification area (Windows):
//! always there while Juvo runs, with the bar, the main window, Stop and
//! Quit. Closing the main window only hides it; Juvo keeps listening.

use tauri::menu::{MenuBuilder, MenuItemBuilder, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, WindowEvent};

/// What a menu entry does. The ids are what the menu reports back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    Bar,
    Main,
    Stop,
    Quit,
}

const ENTRIES: [(Entry, &str, &str); 4] = [
    (Entry::Bar, "bar", "Ask Juvo…"),
    (Entry::Main, "main", "Open Juvo"),
    (Entry::Stop, "stop", "Stop what Juvo is doing"),
    (Entry::Quit, "quit", "Quit Juvo"),
];

fn entry(id: &str) -> Option<Entry> {
    ENTRIES
        .iter()
        .find(|(_, i, _)| *i == id)
        .map(|(e, _, _)| *e)
}

fn act(app: &AppHandle, entry: Entry) {
    match entry {
        Entry::Bar => crate::bar::open_for_typing(app),
        Entry::Main => crate::bar::bar_open_main(app.clone()),
        Entry::Stop => crate::brain::stop_task(app.state()),
        Entry::Quit => {
            // Let go of anything Juvo holds before leaving.
            crate::brain::stop_task(app.state());
            app.exit(0);
        }
    }
}

/// Adds the icon and its menu. Call on the main thread, after the brain is
/// managed.
pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let mut menu = MenuBuilder::new(app);
    for (e, id, label) in ENTRIES {
        if e == Entry::Quit {
            menu = menu.item(&PredefinedMenuItem::separator(app)?);
        }
        menu = menu.item(&MenuItemBuilder::with_id(id, label).build(app)?);
    }
    let mut tray = TrayIconBuilder::with_id("juvo")
        .tooltip("Juvo")
        .menu(&menu.build()?)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| {
            if let Some(e) = entry(event.id().as_ref()) {
                act(app, e);
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;

    // The red button puts the main window away instead of ending Juvo.
    if let Some(main) = app.get_webview_window("main") {
        let window = main.clone();
        main.on_window_event(move |event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_menu_entry_is_found_by_its_id_and_nothing_else_is() {
        for (e, id, label) in ENTRIES {
            assert_eq!(entry(id), Some(e));
            assert!(!label.is_empty());
        }
        assert_eq!(entry(""), None);
        assert_eq!(entry("Quit"), None);
    }

    #[test]
    fn quit_is_last_so_it_is_not_hit_by_accident() {
        assert_eq!(ENTRIES.last().map(|(e, _, _)| *e), Some(Entry::Quit));
        assert_eq!(ENTRIES[0].0, Entry::Bar);
    }
}
