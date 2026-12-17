use std::time::Instant;

use serde::{Deserialize, Serialize};

use super::{PlatformResult, Point};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScrollDirection {
    Up,
    Down,
    Left,
    Right,
}

/// Platform-neutral key names. `hands` maps shortcuts (e.g. `Ctrl` → `Cmd`
/// on macOS) before they reach the platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Key {
    Ctrl,
    /// Command on macOS, Windows key on Windows.
    Meta,
    Alt,
    Shift,
    Enter,
    Escape,
    Tab,
    Space,
    Backspace,
    Delete,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    /// F1–F24.
    F(u8),
    /// A printable character key, e.g. `Char('s')` in Ctrl+S.
    Char(char),
}

impl Key {
    pub fn is_modifier(self) -> bool {
        matches!(self, Key::Ctrl | Key::Meta | Key::Alt | Key::Shift)
    }
}

/// Synthetic mouse and keyboard input (CGEvent / SendInput).
/// Only used in Autopilot mode, and never in tests.
pub trait RawInput: Send + Sync {
    fn move_pointer(&self, to: Point) -> PlatformResult<()>;
    fn click(&self, at: Point, button: MouseButton, count: u8) -> PlatformResult<()>;
    fn scroll(&self, at: Point, direction: ScrollDirection, amount: u32) -> PlatformResult<()>;
    /// Presses modifiers in order, taps the last key, releases in reverse.
    fn key_chord(&self, keys: &[Key]) -> PlatformResult<()>;
    /// Types Unicode text into the focused element. Never log `text`.
    fn type_text(&self, text: &str) -> PlatformResult<()>;
    /// Releases every key and button Juvo may be holding (used by Stop).
    fn release_all(&self) -> PlatformResult<()>;
}

/// Input delivered only to one process's windows (macOS per-process
/// events, Windows window messages). The user's pointer and keyboard focus
/// stay where they are. Some apps ignore such input; callers must verify.
pub trait TargetedInput: Send + Sync {
    fn targeted_click(
        &self,
        pid: u32,
        at: Point,
        button: MouseButton,
        count: u8,
    ) -> PlatformResult<()>;
    fn targeted_scroll(
        &self,
        pid: u32,
        at: Point,
        direction: ScrollDirection,
        amount: u32,
    ) -> PlatformResult<()>;
    fn targeted_key_chord(&self, pid: u32, keys: &[Key]) -> PlatformResult<()>;
    /// Never log `text`.
    fn targeted_type_text(&self, pid: u32, text: &str) -> PlatformResult<()>;
}

/// Marker Juvo stamps on every event it injects, so the user-input monitor
/// can tell them apart from real input ("JUVO" in ASCII).
pub const JUVO_EVENT_TAG: i64 = 0x4A55_564F;

/// What kind of real user input happened. Deliberately coarse: Juvo only
/// needs to know "the user did something" and "the user pressed Escape",
/// never which other key was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UserInputKind {
    Pointer,
    Escape,
    OtherKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UserInputEvent {
    pub kind: UserInputKind,
    pub at: Instant,
}

pub type UserInputListener = Box<dyn Fn(UserInputEvent) + Send + Sync>;

/// Listen-only monitor for real (not Juvo-generated) user input.
/// Implementations must filter out events Juvo injected itself.
pub trait UserInputMonitor: Send + Sync {
    /// Replaces the listener. Called on an OS thread: keep it quick.
    fn set_user_input_listener(&self, listener: UserInputListener) -> PlatformResult<()>;
    fn clear_user_input_listener(&self) -> PlatformResult<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers() {
        assert!(Key::Ctrl.is_modifier());
        assert!(Key::Shift.is_modifier());
        assert!(!Key::Enter.is_modifier());
        assert!(!Key::Char('a').is_modifier());
    }

    #[test]
    fn key_serializes_snake_case() {
        assert_eq!(serde_json::to_string(&Key::PageUp).unwrap(), "\"page_up\"");
    }
}
