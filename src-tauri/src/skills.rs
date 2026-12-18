//! The user's skills in the app: saving the task just finished, the list
//! with rename, phrases, delete and run, and import and export. An
//! imported skill is shown step by step first; nothing is saved or run
//! until the user says so.

use std::fs;

use juvo_core::skills::{Skill, SkillStore};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::brain::Brain;

/// A skill as the Skills screen shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SkillRow {
    id: String,
    name: String,
    phrases: Vec<String>,
    /// Each step in words.
    steps: Vec<String>,
}

fn row(skill: &Skill) -> SkillRow {
    SkillRow {
        id: skill.id.clone(),
        name: skill.name.clone(),
        phrases: skill.phrases.clone(),
        steps: skill
            .steps
            .iter()
            .map(juvo_core::skills::SkillStep::describe)
            .collect(),
    }
}

fn store(app: &AppHandle) -> Result<SkillStore, String> {
    app.path()
        .app_data_dir()
        .map(|d| SkillStore::new(d.join("skills")))
        .map_err(|_| "The app's data folder was not found.".to_owned())
}

/// Hands the skills on disk to the conductor.
pub fn refresh(app: &AppHandle) {
    if let (Ok(skills), Some(brain)) = (store(app), app.try_state::<Brain>()) {
        brain.set_skills(skills.list());
    }
}

fn rows(app: &AppHandle) -> Vec<SkillRow> {
    refresh(app);
    store(app)
        .map(|s| s.list().iter().map(row).collect())
        .unwrap_or_default()
}

fn changed(
    app: &AppHandle,
    id: &str,
    change: impl FnOnce(&mut Skill),
) -> Result<Vec<SkillRow>, String> {
    let skills = store(app)?;
    let mut skill = skills.get(id).ok_or("That skill is not there any more.")?;
    change(&mut skill);
    skills
        .save(skill, false)
        .map_err(|e| format!("That did not work: {e}."))?;
    Ok(rows(app))
}

#[tauri::command]
pub fn skills_list(app: AppHandle) -> Vec<SkillRow> {
    rows(&app)
}

/// "Save as Skill": keeps the task that was just finished.
#[tauri::command]
pub fn skill_save(
    app: AppHandle,
    brain: State<'_, Brain>,
    name: String,
) -> Result<Vec<SkillRow>, String> {
    let skill = brain
        .skill_from_offer(&name)
        .ok_or("There is no finished task to save, or the name is empty.")?;
    store(&app)?
        .save(skill, true)
        .map_err(|e| format!("That did not work: {e}."))?;
    Ok(rows(&app))
}

#[tauri::command]
pub fn skill_rename(app: AppHandle, id: String, name: String) -> Result<Vec<SkillRow>, String> {
    changed(&app, &id, |s| s.name = name.trim().to_owned())
}

/// Replaces the phrases that start a skill.
#[tauri::command]
pub fn skill_set_phrases(
    app: AppHandle,
    id: String,
    phrases: Vec<String>,
) -> Result<Vec<SkillRow>, String> {
    changed(&app, &id, |s| {
        s.phrases = phrases
            .iter()
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty())
            .collect();
    })
}

#[tauri::command]
pub fn skill_delete(app: AppHandle, id: String) -> Result<Vec<SkillRow>, String> {
    store(&app)?
        .delete(&id)
        .map_err(|_| "The skill could not be deleted.")?;
    Ok(rows(&app))
}

/// Runs a skill now, as if the user had said its first phrase.
#[tauri::command]
pub fn skill_run(app: AppHandle, brain: State<'_, Brain>, id: String) -> Result<(), String> {
    let skill = store(&app)?
        .get(&id)
        .ok_or("That skill is not there any more.")?;
    let phrase = skill.phrases.first().ok_or("The skill has no phrase.")?;
    brain.request(phrase);
    Ok(())
}

/// Writes a skill to the Downloads folder and returns where it is.
#[tauri::command]
pub fn skill_export(app: AppHandle, id: String) -> Result<String, String> {
    let skill = store(&app)?
        .get(&id)
        .ok_or("That skill is not there any more.")?;
    let dir = app
        .path()
        .download_dir()
        .map_err(|_| "The Downloads folder was not found.")?;
    let path = dir.join(format!("juvo-skill-{}.json", skill.id));
    fs::write(&path, skill.export()).map_err(|_| "The file could not be written.")?;
    Ok(path.display().to_string())
}

/// Reads a skill someone gave the user, for review. Saves nothing.
#[tauri::command]
pub fn skill_import_preview(text: String) -> Result<SkillRow, String> {
    Skill::import(&text)
        .map(|s| row(&s))
        .map_err(|e| format!("This cannot be used: {e}."))
}

/// Saves a reviewed skill. It runs only when the user starts it.
#[tauri::command]
pub fn skill_import_save(app: AppHandle, text: String) -> Result<Vec<SkillRow>, String> {
    let skill = Skill::import(&text).map_err(|e| format!("This cannot be used: {e}."))?;
    store(&app)?
        .save(skill, true)
        .map_err(|e| format!("That did not work: {e}."))?;
    Ok(rows(&app))
}
