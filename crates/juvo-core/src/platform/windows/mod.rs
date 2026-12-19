//! Windows implementations of the platform traits.
//!
//! The external `windows` crate is always referred to as `::windows` here to
//! avoid confusion with this module's name.

mod apps;
mod capture;
mod input;
mod monitor;
mod permissions;
mod system;
mod talk_keys;
mod uia;

pub use apps::WinApps;
pub use capture::WinScreenSource;
pub use input::WinInput;
pub use monitor::WinInputMonitor;
pub use permissions::WinPermissions;
pub use system::WinSystem;
pub use talk_keys::{watch_talk_keys, TALK_KEYS};
pub use uia::WinAccessibility;

/// Moves a COM interface pointer into shared state. UIA elements may be
/// used from any thread (UIA proxies are free-threaded) and each is only
/// used by one caller at a time behind a mutex.
struct SendBox<T>(T);
// SAFETY: see the type docs.
unsafe impl<T> Send for SendBox<T> {}
