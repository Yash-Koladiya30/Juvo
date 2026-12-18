//! What the user asked Juvo to remember: short notes in the user's own
//! words ("remember that my manager is Priya"), kept in one file in the
//! app's data folder. Nothing gets in here unless the user says
//! "remember …"; the user can read and delete every note; the planner is
//! given them with each request. They are never written to any log.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const FILE_NAME: &str = "notes.json";
/// Older notes make room for new ones.
pub const MAX_NOTES: usize = 40;
pub const MAX_NOTE_CHARS: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub id: u64,
    pub text: String,
    /// When it was added, in milliseconds since 1970.
    pub at_ms: u64,
}

/// The note in a request that asks Juvo to remember something, in English
/// or Hindi. `None` for any other request, and for "remember" with
/// nothing after it.
pub fn remember_request(request: &str) -> Option<String> {
    const STARTS: [&str; 8] = [
        "please remember that ",
        "please remember ",
        "remember that ",
        "remember ",
        "yaad rakho ki ",
        "yaad rakho ",
        "याद रखो कि ",
        "याद रखो ",
    ];
    let said = request.trim().trim_end_matches(['.', '!', '।']).trim();
    let lower = said.to_lowercase();
    let start = STARTS.iter().find(|s| lower.starts_with(**s))?;
    // Lower-casing keeps the length of these phrases, so this cuts cleanly.
    let note = said.get(start.len()..)?.trim();
    // "remember to …" is a task for later, not a fact to keep.
    let bare = ["that", "ki", "कि"].contains(&note.to_lowercase().as_str());
    if note.is_empty() || bare || note.to_lowercase().starts_with("to ") {
        return None;
    }
    Some(tidy(note))
}

fn tidy(text: &str) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.chars().take(MAX_NOTE_CHARS).collect()
}

/// The notes file. Every change is written at once.
#[derive(Debug, Clone)]
pub struct Notes {
    path: PathBuf,
}

impl Notes {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            path: dir.into().join(FILE_NAME),
        }
    }

    /// Oldest first. A missing or unreadable file is no notes.
    pub fn list(&self) -> Vec<Note> {
        fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// The notes as the planner gets them.
    pub fn texts(&self) -> Vec<String> {
        self.list().into_iter().map(|n| n.text).collect()
    }

    fn save(&self, notes: &[Note]) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let part = self.path.with_extension("json.part");
        fs::write(&part, serde_json::to_vec_pretty(notes).unwrap_or_default())?;
        fs::rename(part, &self.path)
    }

    /// Adds a note. The same words again are not kept twice.
    pub fn add(&self, text: &str) -> io::Result<Vec<Note>> {
        let text = tidy(text);
        let mut notes = self.list();
        if text.is_empty() || notes.iter().any(|n| n.text.eq_ignore_ascii_case(&text)) {
            return Ok(notes);
        }
        let at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let id = notes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        notes.push(Note { id, text, at_ms });
        if notes.len() > MAX_NOTES {
            let extra = notes.len() - MAX_NOTES;
            notes.drain(..extra);
        }
        self.save(&notes)?;
        Ok(notes)
    }

    pub fn remove(&self, id: u64) -> io::Result<Vec<Note>> {
        let mut notes = self.list();
        notes.retain(|n| n.id != id);
        self.save(&notes)?;
        Ok(notes)
    }

    pub fn clear(&self) -> io::Result<()> {
        match fs::remove_file(&self.path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_request_to_remember_makes_a_note() {
        let note = |s| remember_request(s);
        assert_eq!(
            note("Remember that my manager is Priya.").as_deref(),
            Some("my manager is Priya")
        );
        assert_eq!(
            note("please remember I write dates as 18 Dec").as_deref(),
            Some("I write dates as 18 Dec")
        );
        assert_eq!(
            note("yaad rakho ki mera printer HP hai").as_deref(),
            Some("mera printer HP hai")
        );
        assert_eq!(
            note("याद रखो कि मेरा नाम यश है।").as_deref(),
            Some("मेरा नाम यश है")
        );
        assert_eq!(
            note("  remember   spaces   go  ").as_deref(),
            Some("spaces go")
        );
        assert_eq!(note("remember"), None);
        assert_eq!(note("remember that"), None);
        assert_eq!(note("Remember to send the report"), None);
        assert_eq!(note("open the file I asked you to remember"), None);
        assert_eq!(note("do you remember my manager"), None);
    }

    #[test]
    fn notes_are_kept_listed_and_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let notes = Notes::new(dir.path());
        assert!(notes.list().is_empty());
        notes.add("my manager is Priya").unwrap();
        notes.add("My Manager Is Priya").unwrap();
        let all = notes.add("I use British spelling").unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(
            notes.texts(),
            vec!["my manager is Priya", "I use British spelling"]
        );
        // Another handle on the same folder sees them: they are on disk.
        assert_eq!(Notes::new(dir.path()).list(), all);
        assert_eq!(notes.remove(all[0].id).unwrap().len(), 1);
        // A new note never reuses the id of one still there.
        assert_ne!(notes.add("x").unwrap().last().unwrap().id, all[1].id);
        notes.clear().unwrap();
        notes.clear().unwrap();
        assert!(notes.list().is_empty());
    }

    #[test]
    fn long_notes_are_cut_and_old_ones_make_room() {
        let dir = tempfile::tempdir().unwrap();
        let notes = Notes::new(dir.path());
        let long = notes.add(&"य".repeat(500)).unwrap();
        assert_eq!(long[0].text.chars().count(), MAX_NOTE_CHARS);
        for i in 0..MAX_NOTES + 5 {
            notes.add(&format!("note {i}")).unwrap();
        }
        let all = notes.list();
        assert_eq!(all.len(), MAX_NOTES);
        assert_eq!(all.last().unwrap().text, format!("note {}", MAX_NOTES + 4));
        assert!(!all.iter().any(|n| n.text == "note 0"));
    }

    #[test]
    fn a_broken_file_is_no_notes_not_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE_NAME), "not json").unwrap();
        assert!(Notes::new(dir.path()).list().is_empty());
    }
}
