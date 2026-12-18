//! Spoken replies: Juvo can say its results and questions out loud. Off by
//! default. The words are spoken by the system's own voice on this
//! computer, so nothing is downloaded and nothing leaves it.

use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use crate::brain::conductor::TaskUpdate;

/// Longer replies are cut: a spoken paragraph is not a summary.
const MAX_SPOKEN: usize = 300;

/// What to say for an update, if anything: results, reasons for giving
/// up, and questions. Steps and notes are only shown.
pub fn spoken(update: &TaskUpdate) -> Option<String> {
    let text = match update {
        TaskUpdate::Finished { summary } => summary,
        TaskUpdate::GaveUp { reason } => reason,
        TaskUpdate::Confirm { question, .. } => question,
        _ => return None,
    };
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return None;
    }
    Some(match text.char_indices().nth(MAX_SPOKEN) {
        Some((cut, _)) => format!("{}…", text[..cut].trim_end()),
        None => text,
    })
}

/// Says text out loud. A new sentence replaces the one being spoken.
pub trait Speaker: Send + Sync {
    fn say(&self, text: &str);
    /// Stops speaking at once.
    fn stop(&self);
}

/// The system's own voice, run as a separate program. The text is handed
/// over on standard input, never as part of a command line.
#[derive(Default, Clone)]
pub struct SystemSpeaker {
    speaking: Arc<Mutex<Option<Child>>>,
}

impl SystemSpeaker {
    pub fn new() -> Self {
        Self::default()
    }

    fn program() -> Command {
        if cfg!(target_os = "windows") {
            let mut c = Command::new("powershell");
            c.args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Add-Type -AssemblyName System.Speech; (New-Object System.Speech.Synthesis.SpeechSynthesizer).Speak([Console]::In.ReadToEnd())",
            ]);
            c
        } else {
            // With no text given, `say` reads what to say from standard input.
            Command::new("/usr/bin/say")
        }
    }
}

impl SystemSpeaker {
    /// Something is being said right now.
    pub fn is_speaking(&self) -> bool {
        let mut speaking = self.speaking.lock().unwrap_or_else(|e| e.into_inner());
        match speaking.as_mut().map(Child::try_wait) {
            Some(Ok(None)) => true,
            _ => {
                // Finished (or lost): nothing to keep.
                *speaking = None;
                false
            }
        }
    }
}

impl Speaker for SystemSpeaker {
    fn say(&self, text: &str) {
        self.stop();
        let child = Self::program()
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = child else { return };
        if let Some(mut input) = child.stdin.take() {
            let _ = input.write_all(text.as_bytes());
        }
        *self.speaking.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
    }

    fn stop(&self) {
        if let Some(mut child) = self
            .speaking
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_reasons_and_questions_are_spoken() {
        let said = |u| spoken(&u);
        assert_eq!(
            said(TaskUpdate::Finished {
                summary: "Saved  the\nfile.".into()
            })
            .as_deref(),
            Some("Saved the file.")
        );
        assert_eq!(
            said(TaskUpdate::GaveUp {
                reason: "I could not find Save.".into()
            })
            .as_deref(),
            Some("I could not find Save.")
        );
        assert_eq!(
            said(TaskUpdate::Confirm {
                question: "Send the email?".into(),
                seconds: 10
            })
            .as_deref(),
            Some("Send the email?")
        );
    }

    #[test]
    fn steps_and_empty_results_are_not() {
        assert_eq!(
            spoken(&TaskUpdate::Step {
                why: Some("x".into()),
                target: None
            }),
            None
        );
        assert_eq!(
            spoken(&TaskUpdate::Thinking {
                request: "x".into()
            }),
            None
        );
        assert_eq!(spoken(&TaskUpdate::Stopped), None);
        assert_eq!(
            spoken(&TaskUpdate::Finished {
                summary: "  ".into()
            }),
            None
        );
    }

    #[test]
    fn a_long_reply_is_cut_between_characters() {
        let long = "नमस्ते ".repeat(100);
        let said = spoken(&TaskUpdate::Finished { summary: long }).unwrap();
        assert_eq!(said.chars().count(), MAX_SPOKEN + 1);
        assert!(said.ends_with('…'));
    }
}
