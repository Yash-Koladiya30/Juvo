//! Private Window: the user picks one app, and Juvo sees and acts only in
//! that app's windows. Chosen on the "what is sent" part of Setup.

use juvo_core::platform::{AppControl, AppId, OsApps};
use juvo_core::settings::SettingsStore;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::brain::Brain;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppChoice {
    id: String,
    name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sharing {
    /// The one app Juvo is limited to, or `None` for every app.
    only: Option<String>,
    /// Apps running now, to choose from. Juvo itself is left out.
    apps: Vec<AppChoice>,
}

/// Running apps by name, each once, without Juvo and without `own_pid`.
fn choices(running: Vec<(String, String, u32)>, own_pid: u32, own_id: &str) -> Vec<AppChoice> {
    let mut apps: Vec<AppChoice> = running
        .into_iter()
        .filter(|(id, name, pid)| *pid != own_pid && id != own_id && !name.trim().is_empty())
        .map(|(id, name, _)| AppChoice { id, name })
        .collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps.dedup_by(|a, b| a.id == b.id);
    apps
}

fn sharing(app: &AppHandle) -> Sharing {
    let settings = crate::accounts::load_settings(app);
    let running = OsApps::new()
        .running_apps()
        .unwrap_or_default()
        .into_iter()
        .map(|a| (a.id.0, a.name, a.pid))
        .collect();
    Sharing {
        only: settings.privacy.private_window_app.map(|a| a.0),
        apps: choices(running, std::process::id(), &app.config().identifier),
    }
}

#[tauri::command]
pub fn sharing_status(app: AppHandle) -> Sharing {
    sharing(&app)
}

/// Limits Juvo to one app, or with `None` lifts the limit. Used from the
/// next request on, and kept for the next start.
#[tauri::command]
pub fn sharing_set(
    app: AppHandle,
    brain: State<'_, Brain>,
    only: Option<String>,
) -> Result<Sharing, String> {
    let only = only.filter(|id| !id.trim().is_empty()).map(AppId);
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|_| "The settings folder was not found.")?;
    let store = SettingsStore::new(dir);
    let mut settings = crate::accounts::load_settings(&app);
    settings.privacy.private_window_app = only.clone();
    store
        .save(&settings)
        .map_err(|_| "The settings could not be saved.")?;
    brain.set_private_app(only);
    Ok(sharing(&app))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, name: &str, pid: u32) -> (String, String, u32) {
        (id.into(), name.into(), pid)
    }

    #[test]
    fn lists_running_apps_by_name_without_juvo_or_doubles() {
        let listed = choices(
            vec![
                app("com.b", "notes", 2),
                app("app.juvo.desktop", "Juvo", 9),
                app("com.a", "Mail", 1),
                app("com.b", "notes", 3),
                app("com.me", "This process", 7),
                app("com.c", "  ", 4),
            ],
            7,
            "app.juvo.desktop",
        );
        let names: Vec<&str> = listed.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["Mail", "notes"]);
    }
}
