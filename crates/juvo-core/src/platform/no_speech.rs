//! Where Juvo does not use the computer's own speech recogniser.
//!
//! Windows has two, and neither fits: the modern one listens to the
//! microphone itself (it cannot take a recording) and sends dictation to
//! Microsoft, and the older desktop one knows English only and hears it
//! poorly. On Windows Juvo hears with its own model or an account.

use crate::ears::{SpeechToText, SttError, Transcript, Utterance};
use crate::settings::SpeechLanguage;

#[derive(Debug, Default, Clone, Copy)]
pub struct NoSystemSpeech;

impl NoSystemSpeech {
    pub fn new() -> Self {
        Self
    }

    /// None: there is nothing to recognise with.
    pub fn languages(&self, _wanted: &[SpeechLanguage]) -> Vec<SpeechLanguage> {
        Vec::new()
    }
}

impl SpeechToText for NoSystemSpeech {
    fn name(&self) -> &str {
        "none"
    }

    fn transcribe(&self, _: &Utterance, _: &[SpeechLanguage]) -> Result<Transcript, SttError> {
        Err(SttError::Backend(
            "this computer has no speech recogniser Juvo can use".into(),
        ))
    }
}
