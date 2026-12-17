//! Hearing the user: push-to-talk, microphone audio and (next in M3) local
//! speech-to-text. Audio stays in memory and is dropped after use; it is
//! never written to disk or logged.

mod audio;
mod hold;
mod resample;
mod talk;

pub use audio::{level, Utterance, SAMPLE_RATE};
pub use hold::HoldTiming;
pub use resample::Resampler;
pub use talk::{PushToTalk, TalkEvent};
