//! OS-level commands that are not app actions.

use serde::{Deserialize, Serialize};

use super::PlatformResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemCommand {
    VolumeUp,
    VolumeDown,
    /// 0–100.
    VolumeSet(u8),
    Mute,
    Unmute,
    BrightnessUp,
    BrightnessDown,
    PlayPause,
    NextTrack,
    PreviousTrack,
    LockScreen,
    /// Saves a screenshot where the OS normally puts them.
    Screenshot,
}

/// Volume, media keys, brightness, lock and screenshots.
pub trait SystemControl: Send + Sync {
    fn system(&self, command: SystemCommand) -> PlatformResult<()>;
}
