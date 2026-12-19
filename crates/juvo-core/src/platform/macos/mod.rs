//! macOS implementations of the platform traits.

mod apps;
mod ax;
mod ax_map;
mod capture;
mod input;
mod keys;
mod monitor;
mod permissions;
mod shortcuts;
mod speech;
mod system;
mod talk_keys;

pub use apps::MacApps;
pub use ax::MacAccessibility;
pub use capture::MacScreenSource;
pub use input::MacInput;
pub use monitor::MacInputMonitor;
pub use permissions::MacPermissions;
pub use shortcuts::system_uses_hotkey;
pub use speech::{ask_speech_permission, speech_permission, MacSpeech};
pub use system::MacSystem;
pub use talk_keys::{watch_talk_keys, TALK_KEYS};

/// Moves a non-`Send` Objective-C object out of a completion handler.
/// Safe here because the sender never touches the object after sending,
/// and the receiver is the only user afterwards.
struct SendBox<T>(T);
// SAFETY: see the type docs; ownership is handed over exactly once.
unsafe impl<T> Send for SendBox<T> {}
