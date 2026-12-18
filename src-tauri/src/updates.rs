//! The update check on the Settings screen: a button, and an optional
//! check once a day. Juvo only says that a newer version exists and opens
//! the releases page; it never downloads or installs by itself.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use juvo_core::providers::updates::{check, UpdateCheck, RELEASES_PAGE};
use juvo_core::settings::SettingsStore;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

const EVENT: &str = "update";
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// What the last check found, kept between starts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Last {
    at_ms: u64,
    newer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UpdateStatus {
    current: String,
    daily: bool,
    /// A newer version the last check found, if any.
    newer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Found {
    Current,
    Newer {
        version: String,
    },
    /// Juvo has no release yet.
    None,
    Failed,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// A day has passed since the last check (or the clock went backwards).
fn due(last_ms: u64, now_ms: u64) -> bool {
    now_ms < last_ms || now_ms - last_ms >= DAY_MS
}

fn last_file(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|d| d.join("update-check.json"))
}

fn read_last(app: &AppHandle) -> Last {
    last_file(app)
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn current(app: &AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Asks, and remembers the answer. A failed check changes nothing, so it
/// is tried again next time.
fn ask(app: &AppHandle) -> Found {
    let found = match check(&current(app)) {
        UpdateCheck::Current => Found::Current,
        UpdateCheck::Newer(version) => Found::Newer { version },
        UpdateCheck::NoRelease => Found::None,
        UpdateCheck::Failed => return Found::Failed,
    };
    let last = Last {
        at_ms: now_ms(),
        newer: match &found {
            Found::Newer { version } => Some(version.clone()),
            _ => None,
        },
    };
    if let Some(path) = last_file(app) {
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let _ = fs::write(path, serde_json::to_vec(&last).unwrap_or_default());
    }
    found
}

/// At start: the daily check, if the user switched it on and a day has
/// passed. In the background, so the app opens at once.
pub fn start(app: &AppHandle, daily: bool) {
    if !daily || !due(read_last(app).at_ms, now_ms()) {
        return;
    }
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("juvo-update-check".into())
        .spawn(move || {
            if let Found::Newer { version } = ask(&app) {
                let _ = app.emit(EVENT, version);
            }
        });
}

#[tauri::command]
pub fn update_status(app: AppHandle) -> UpdateStatus {
    let settings = crate::accounts::load_settings(&app);
    let current = current(&app);
    // A newer version found earlier that has since been installed is old news.
    let newer = read_last(&app)
        .newer
        .filter(|v| juvo_core::providers::updates::is_newer(&current, v));
    UpdateStatus {
        current,
        daily: settings.general.update_check_daily,
        newer,
    }
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Found {
    ask(&app)
}

#[tauri::command]
pub fn update_set_daily(app: AppHandle, on: bool) -> Result<bool, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|_| "The settings folder was not found.")?;
    let mut settings = crate::accounts::load_settings(&app);
    settings.general.update_check_daily = on;
    SettingsStore::new(dir)
        .save(&settings)
        .map_err(|_| "The settings could not be saved.")?;
    Ok(on)
}

/// Opens Juvo's releases page in the user's browser. Always this one
/// address, never one from an answer.
#[tauri::command]
pub fn update_open() {
    let mut command = if cfg!(target_os = "windows") {
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        Command::new("/usr/bin/open")
    };
    let _ = command.arg(RELEASES_PAGE).status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_daily_check_waits_a_day() {
        assert!(due(0, DAY_MS));
        assert!(due(1_000, 1_000 + DAY_MS));
        assert!(!due(1_000, 1_000 + DAY_MS - 1));
        assert!(!due(5_000, 5_000));
        // The clock was set back: check, do not wait for years.
        assert!(due(10_000, 9_000));
    }

    #[test]
    fn answers_have_stable_shapes() {
        let json = |f: Found| serde_json::to_string(&f).unwrap();
        assert_eq!(json(Found::Current), r#"{"state":"current"}"#);
        assert_eq!(
            json(Found::Newer {
                version: "0.2.0".into()
            }),
            r#"{"state":"newer","version":"0.2.0"}"#
        );
        assert_eq!(json(Found::None), r#"{"state":"none"}"#);
        assert_eq!(json(Found::Failed), r#"{"state":"failed"}"#);
    }
}
