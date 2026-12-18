//! Reading and saving the user's settings from the Settings screen.

use juvo_core::settings::{Issue, Settings, SettingsStore};
use tauri::{AppHandle, Manager};

fn store(app: &AppHandle) -> Result<SettingsStore, Vec<Issue>> {
    app.path()
        .app_config_dir()
        .map(SettingsStore::new)
        .map_err(|_| problem("The settings folder was not found."))
}

fn problem(text: &str) -> Vec<Issue> {
    vec![Issue {
        field: String::new(),
        problem: text.into(),
    }]
}

/// The saved settings, or the defaults when there are none.
#[tauri::command]
pub fn settings_get(app: AppHandle) -> Settings {
    store(&app)
        .ok()
        .and_then(|s| s.load().ok())
        .map(|l| l.settings)
        .unwrap_or_default()
}

/// Checks and saves. Returns what was saved, or what is wrong with it;
/// nothing is saved while anything is wrong.
#[tauri::command]
pub fn settings_set(app: AppHandle, settings: Settings) -> Result<Settings, Vec<Issue>> {
    let issues = settings.validate();
    if !issues.is_empty() {
        return Err(issues);
    }
    store(&app)?
        .save(&settings)
        .map_err(|_| problem("The settings could not be saved."))?;
    Ok(settings)
}
