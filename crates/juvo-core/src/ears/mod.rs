//! Hearing the user: push-to-talk, microphone audio and local speech-to-text
//! (the recogniser itself lives in `juvo-speech`). Audio stays in memory and is dropped after use; it is
//! never written to disk or logged.

mod audio;
mod hold;
mod resample;
mod speech;
mod talk;

pub use audio::{level, Utterance, SAMPLE_RATE};
pub use hold::HoldTiming;
pub use resample::Resampler;
pub use speech::{
    clean_transcript, Dictation, DictationEvent, ScriptedStt, SpeechToText, SttError, Transcript,
};
pub use talk::{PushToTalk, TalkEvent};
