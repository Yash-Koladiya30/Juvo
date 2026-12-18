//! What the user asked Juvo to remember (see `juvo_core::memory`): saying
//! or typing "remember …" adds a note, the Settings screen lists and
//! deletes them, and the planner gets them with each request.

use juvo_core::brain::conductor::TaskUpdate;
use std::sync::Mutex;

use juvo_core::memory::{remember_request, Note, Notes, Past, Recent};
use juvo_core::settings::SettingsStore;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::brain::Brain;

fn store(app: &AppHandle) -> Result<Notes, String> {
    app.path()
        .app_data_dir()
        .map(Notes::new)
        .map_err(|_| "The app's data folder was not found.".to_owned())
}

fn recent_store(app: &AppHandle) -> Result<Recent, String> {
    app.path()
        .app_data_dir()
        .map(Recent::new)
        .map_err(|_| "The app's data folder was not found.".to_owned())
}

fn remembers_recent(app: &AppHandle) -> bool {
    crate::accounts::load_settings(app).privacy.remember_recent
}

/// Hands the notes and recent requests on disk to the planner.
pub fn refresh(app: &AppHandle) {
    let Some(brain) = app.try_state::<Brain>() else {
        return;
    };
    if let Ok(notes) = store(app) {
        brain.set_notes(notes.texts());
    }
    let recent = match recent_store(app) {
        Ok(r) if remembers_recent(app) => r.texts(),
        _ => Vec::new(),
    };
    brain.set_recent(recent);
}

/// The request being worked on, until it ends.
#[derive(Default)]
pub struct Tracker(Mutex<Option<String>>);

/// What a task update means for the list of recent requests: the request
/// to keep and whether it was finished, once it has ended.
fn ended(pending: &mut Option<String>, update: &TaskUpdate) -> Option<(String, bool)> {
    match update {
        TaskUpdate::Thinking { request } => {
            *pending = Some(request.clone());
            None
        }
        TaskUpdate::Finished { .. } => pending.take().map(|r| (r, true)),
        TaskUpdate::GaveUp { .. } => pending.take().map(|r| (r, false)),
        // A stopped request was not wanted after all.
        TaskUpdate::Stopped => {
            *pending = None;
            None
        }
        _ => None,
    }
}

/// Follows the conductor's updates and keeps each request that ended,
/// while the user leaves "remember my recent requests" on.
pub fn observe(app: &AppHandle, update: &TaskUpdate) {
    let Some(tracker) = app.try_state::<Tracker>() else {
        return;
    };
    let done = ended(
        &mut tracker.0.lock().unwrap_or_else(|e| e.into_inner()),
        update,
    );
    let Some((request, finished)) = done else {
        return;
    };
    if !remembers_recent(app) {
        return;
    }
    if let Ok(recent) = recent_store(app) {
        if recent.add(&request, finished).is_ok() {
            refresh(app);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RecentStatus {
    on: bool,
    /// Oldest first.
    items: Vec<Past>,
}

fn recent_status(app: &AppHandle) -> RecentStatus {
    RecentStatus {
        on: remembers_recent(app),
        items: recent_store(app).map(|r| r.list()).unwrap_or_default(),
    }
}

#[tauri::command]
pub fn recent_list(app: AppHandle) -> RecentStatus {
    recent_status(&app)
}

/// Switches remembering recent requests on or off. Off also forgets what
/// was kept.
#[tauri::command]
pub fn recent_set(app: AppHandle, on: bool) -> Result<RecentStatus, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|_| "The settings folder was not found.")?;
    let mut settings = crate::accounts::load_settings(&app);
    settings.privacy.remember_recent = on;
    SettingsStore::new(dir)
        .save(&settings)
        .map_err(|_| "The settings could not be saved.")?;
    if !on {
        recent_store(&app)?
            .clear()
            .map_err(|_| "The requests could not be deleted.")?;
    }
    refresh(&app);
    Ok(recent_status(&app))
}

#[tauri::command]
pub fn recent_clear(app: AppHandle) -> Result<RecentStatus, String> {
    recent_store(&app)?
        .clear()
        .map_err(|_| "The requests could not be deleted.")?;
    refresh(&app);
    Ok(recent_status(&app))
}

/// If `request` asks Juvo to remember something, keeps it and answers in
/// the bar. Returns whether it did: such a request is not a task.
pub fn take(app: &AppHandle, request: &str) -> bool {
    let Some(note) = remember_request(request) else {
        return false;
    };
    let _ = app.emit(
        "task",
        TaskUpdate::Thinking {
            request: "Remember this".into(),
        },
    );
    let kept = store(app).and_then(|s| {
        s.add(&note)
            .map_err(|_| "The note could not be saved.".to_owned())
    });
    let update = match kept {
        Ok(_) => {
            refresh(app);
            TaskUpdate::Finished {
                summary: "I will remember that. You can see and delete it in Settings.".into(),
            }
        }
        Err(reason) => TaskUpdate::GaveUp { reason },
    };
    let _ = app.emit("task", update);
    true
}

#[tauri::command]
pub fn notes_list(app: AppHandle) -> Vec<Note> {
    store(&app).map(|s| s.list()).unwrap_or_default()
}

#[tauri::command]
pub fn notes_add(app: AppHandle, text: String) -> Result<Vec<Note>, String> {
    let notes = store(&app)?
        .add(&text)
        .map_err(|_| "The note could not be saved.")?;
    refresh(&app);
    Ok(notes)
}

#[tauri::command]
pub fn notes_remove(app: AppHandle, id: u64) -> Result<Vec<Note>, String> {
    let notes = store(&app)?
        .remove(id)
        .map_err(|_| "The note could not be deleted.")?;
    refresh(&app);
    Ok(notes)
}

#[tauri::command]
pub fn notes_clear(app: AppHandle) -> Result<Vec<Note>, String> {
    store(&app)?
        .clear()
        .map_err(|_| "The notes could not be deleted.")?;
    refresh(&app);
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_kept_when_it_ends_and_not_when_it_was_stopped() {
        let mut pending = None;
        let thinking = |r: &str| TaskUpdate::Thinking { request: r.into() };
        assert_eq!(ended(&mut pending, &thinking("open the report")), None);
        assert_eq!(
            ended(
                &mut pending,
                &TaskUpdate::Step {
                    why: None,
                    target: None
                }
            ),
            None
        );
        assert_eq!(
            ended(
                &mut pending,
                &TaskUpdate::Finished {
                    summary: "s".into()
                }
            ),
            Some(("open the report".into(), true))
        );
        // Nothing is kept twice.
        assert_eq!(
            ended(
                &mut pending,
                &TaskUpdate::Finished {
                    summary: "s".into()
                }
            ),
            None
        );
        ended(&mut pending, &thinking("email it"));
        assert_eq!(
            ended(&mut pending, &TaskUpdate::GaveUp { reason: "r".into() }),
            Some(("email it".into(), false))
        );
        ended(&mut pending, &thinking("delete everything"));
        assert_eq!(ended(&mut pending, &TaskUpdate::Stopped), None);
        assert_eq!(
            ended(
                &mut pending,
                &TaskUpdate::Finished {
                    summary: "s".into()
                }
            ),
            None
        );
    }
}
