//! The activity log in the app: what Juvo did, for the user to read,
//! export or delete. The log never holds screen content, typed text or
//! audio (see `juvo_core::audit`).

use std::time::{SystemTime, UNIX_EPOCH};

use juvo_core::audit::{AuditEntry, AuditFilter, AuditLog};
use juvo_core::platform::{AppControl, OsApps};
use tauri::{AppHandle, Manager};

/// The newest entries shown at once; older ones stay on disk.
const SHOWN: usize = 2_000;

pub fn log(app: &AppHandle) -> Option<AuditLog> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|d| AuditLog::new(d.join("audit")))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Removes entries older than the user's retention setting.
pub fn prune(app: &AppHandle, retention_days: u32) {
    if let Some(log) = log(app) {
        let _ = log.prune(retention_days, now_ms());
    }
}

/// Newest first.
fn newest(mut entries: Vec<AuditEntry>) -> Vec<AuditEntry> {
    entries.reverse();
    entries.truncate(SHOWN);
    entries
}

/// Apps by the names people know them by: the log keeps an app's id
/// (`com.apple.calculator`), shown as its name while the app is running.
fn named(mut entries: Vec<AuditEntry>, running: &[(String, String)]) -> Vec<AuditEntry> {
    for entry in &mut entries {
        let name = entry
            .app
            .as_ref()
            .and_then(|id| running.iter().find(|(i, _)| i == id))
            .map(|(_, name)| name.clone());
        if name.is_some() {
            entry.app = name;
        }
    }
    entries
}

#[tauri::command]
pub fn activity_list(app: AppHandle) -> Result<Vec<AuditEntry>, String> {
    let log = log(&app).ok_or("The activity log is not available.")?;
    let running: Vec<(String, String)> = OsApps::new()
        .running_apps()
        .unwrap_or_default()
        .into_iter()
        .map(|a| (a.id.0, a.name))
        .collect();
    log.read(&AuditFilter::default())
        .map(|entries| named(newest(entries), &running))
        .map_err(|_| "The activity log could not be read.".into())
}

/// Writes everything to a file in the Downloads folder and returns its path.
#[tauri::command]
pub fn activity_export(app: AppHandle) -> Result<String, String> {
    let log = log(&app).ok_or("The activity log is not available.")?;
    let folder = app
        .path()
        .download_dir()
        .map_err(|_| "The Downloads folder was not found.")?;
    let path = folder.join(format!("juvo-activity-{}.json", now_ms() / 1000));
    log.export(&AuditFilter::default(), &path)
        .map_err(|_| "The file could not be written.")?;
    Ok(path.display().to_string())
}

#[tauri::command]
pub fn activity_delete_all(app: AppHandle) -> Result<(), String> {
    let log = log(&app).ok_or("The activity log is not available.")?;
    log.delete_all()
        .map_err(|_| "The activity log could not be deleted.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use juvo_core::audit::AuditResult;
    use juvo_core::mode::Mode;

    #[test]
    fn newest_first_and_capped() {
        let entry = |at_ms| AuditEntry {
            at_ms,
            app: None,
            mode: Mode::Assist,
            action: "click".into(),
            shortcut: None,
            opened: None,
            target_role: None,
            target_label: None,
            via: None,
            result: AuditResult::Done,
        };
        let shown = newest((0..(SHOWN as u64 + 5)).map(entry).collect());
        assert_eq!(shown.len(), SHOWN);
        assert_eq!(shown[0].at_ms, SHOWN as u64 + 4);
        assert!(shown.windows(2).all(|w| w[0].at_ms > w[1].at_ms));

        // Running apps are shown by name; others keep their id.
        let mut a = entry(1);
        a.app = Some("com.apple.calculator".into());
        let mut b = entry(2);
        b.app = Some("com.example.gone".into());
        let running = [("com.apple.calculator".to_owned(), "Calculator".to_owned())];
        let shown = named(vec![a, b, entry(3)], &running);
        let apps: Vec<_> = shown.iter().map(|e| e.app.as_deref()).collect();
        assert_eq!(apps, [Some("Calculator"), Some("com.example.gone"), None]);
    }
}
