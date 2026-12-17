use super::{PlatformError, PlatformResult};

/// What an open microphone delivers.
#[derive(Clone, PartialEq)]
pub enum MicEvent {
    /// 16 kHz mono samples in -1.0..=1.0.
    Samples(Vec<f32>),
    /// The microphone stopped by itself (unplugged, taken away).
    Lost(PlatformError),
}

impl std::fmt::Debug for MicEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // Never print audio.
            MicEvent::Samples(s) => write!(f, "Samples({} samples)", s.len()),
            MicEvent::Lost(e) => write!(f, "Lost({e:?})"),
        }
    }
}

/// Called on an audio thread, in order.
pub type MicListener = Box<dyn FnMut(MicEvent) + Send>;

/// An open microphone. Dropping it closes the microphone.
pub struct MicSession(Option<Box<dyn FnOnce() + Send>>);

impl MicSession {
    pub fn new(close: impl FnOnce() + Send + 'static) -> Self {
        Self(Some(Box::new(close)))
    }
}

impl Drop for MicSession {
    fn drop(&mut self) {
        if let Some(close) = self.0.take() {
            close();
        }
    }
}

/// The user's default microphone. Audio stays in memory: implementations
/// must never write it to disk or log it.
pub trait Microphone: Send + Sync {
    /// Opens the microphone and returns once it is running.
    fn open_microphone(&self, listener: MicListener) -> PlatformResult<MicSession>;
}
