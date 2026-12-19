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
    let store = store(&app)?;
    let saved = store.load().map(|l| l.settings).unwrap_or_default();
    let settings = with_screen_edits(saved, settings);
    let issues = settings.validate();
    if !issues.is_empty() {
        return Err(issues);
    }
    store
        .save(&settings)
        .map_err(|_| problem("The settings could not be saved."))?;
    if let Some(follow) = app.try_state::<crate::overlay::SparkFollow>() {
        follow.set(settings.ui.spark_follows_pointer);
    }
    Ok(settings)
}

/// Takes from the screen's copy only what the Settings screen edits. The
/// rest is changed elsewhere (Live in the panel, an account in Setup, the
/// bar's place) and is kept as saved, so a screen opened earlier cannot
/// undo a change made since.
fn with_screen_edits(mut saved: Settings, screen: Settings) -> Settings {
    saved.general.hotkey = screen.general.hotkey;
    saved.general.speech_languages = screen.general.speech_languages;
    saved.general.wake_word_enabled = screen.general.wake_word_enabled;
    saved.general.wake_sensitivity = screen.general.wake_sensitivity;
    saved.modes = screen.modes;
    saved.safety.max_steps = screen.safety.max_steps;
    saved.privacy.audit_retention_days = screen.privacy.audit_retention_days;
    saved.privacy.crash_reports = screen.privacy.crash_reports;
    saved.ui.motion = screen.ui.motion;
    saved.ui.spark_follows_pointer = screen.ui.spark_follows_pointer;
    saved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_copy_of_the_screen_keeps_changes_made_elsewhere() {
        let mut saved = Settings::default();
        saved.voice.live = true;
        saved.voice.tts_enabled = true;
        saved.models.planner = Some("chatgpt/gpt-5".into());
        saved.general.update_check_daily = true;
        saved.privacy.remember_recent = false;
        saved.ui.bar_position = Some((10, 20));
        let mut screen = Settings::default();
        screen.general.wake_word_enabled = false;
        screen.safety.max_steps = 12;
        let merged = with_screen_edits(saved.clone(), screen);
        assert!(!merged.general.wake_word_enabled, "the screen's edit");
        assert_eq!(merged.safety.max_steps, 12);
        assert_eq!(merged.voice, saved.voice);
        assert_eq!(merged.models, saved.models);
        assert!(merged.general.update_check_daily);
        assert!(!merged.privacy.remember_recent);
        assert_eq!(merged.ui.bar_position, Some((10, 20)));
    }
}
