//! What the user asked Juvo to remember (see `juvo_core::memory`): saying
//! or typing "remember …" adds a note, the Settings screen lists and
//! deletes them, and the planner gets them with each request.

use juvo_core::brain::conductor::TaskUpdate;
use juvo_core::memory::{remember_request, Note, Notes};
use tauri::{AppHandle, Emitter, Manager};

use crate::brain::Brain;

fn store(app: &AppHandle) -> Result<Notes, String> {
    app.path()
        .app_data_dir()
        .map(Notes::new)
        .map_err(|_| "The app's data folder was not found.".to_owned())
}

/// Hands the notes on disk to the planner.
pub fn refresh(app: &AppHandle) {
    if let (Ok(notes), Some(brain)) = (store(app), app.try_state::<Brain>()) {
        brain.set_notes(notes.texts());
    }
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
