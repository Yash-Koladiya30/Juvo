//! Juvo's operating modes (see SPEC §4.2).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Highlights targets only; performs nothing.
    Preview,
    /// Acts through accessibility APIs without taking the pointer.
    #[default]
    Assist,
    /// May use the real mouse and keyboard. Opt-in.
    Autopilot,
    /// Draws guidance; never clicks or types.
    Teach,
}

impl Mode {
    /// Whether this mode may change anything in other apps.
    pub fn performs_actions(self) -> bool {
        matches!(self, Mode::Assist | Mode::Autopilot)
    }

    /// Whether this mode may use synthetic mouse/keyboard input.
    pub fn allows_raw_input(self) -> bool {
        self == Mode::Autopilot
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_assist() {
        assert_eq!(Mode::default(), Mode::Assist);
    }

    #[test]
    fn capabilities() {
        assert!(!Mode::Preview.performs_actions());
        assert!(!Mode::Teach.performs_actions());
        assert!(Mode::Assist.performs_actions());
        assert!(!Mode::Assist.allows_raw_input());
        assert!(Mode::Autopilot.allows_raw_input());
    }
}
