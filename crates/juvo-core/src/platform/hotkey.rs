use std::time::Instant;

use super::PlatformResult;
use crate::settings::Hotkey;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyState {
    Pressed,
    Released,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeyEvent {
    pub state: HotkeyState,
    pub at: Instant,
}

pub type HotkeyListener = Box<dyn Fn(HotkeyEvent) + Send + Sync>;

/// One system-wide hotkey (push-to-talk / open the bar). The front app does
/// not see the key while Juvo holds it.
pub trait GlobalHotkey: Send + Sync {
    /// Takes `hotkey`, replacing the previous one. Call on the app's main
    /// thread. Fails with [`super::PlatformError::HotkeyTaken`] when the
    /// system or another app already uses it; the previous one then stays.
    /// The listener runs on an OS thread: keep it quick.
    fn set_hotkey(&self, hotkey: &Hotkey, listener: HotkeyListener) -> PlatformResult<()>;
    fn clear_hotkey(&self) -> PlatformResult<()>;
}
