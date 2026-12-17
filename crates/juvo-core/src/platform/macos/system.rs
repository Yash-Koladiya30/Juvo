//! System commands on macOS: media keys via system-defined key events (so
//! the usual on-screen indicators appear), AppleScript for exact volume and
//! unmute, the standard lock shortcut, and `screencapture` for screenshots.

use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
use objc2_core_graphics::{CGEvent, CGEventTapLocation};
use objc2_foundation::NSPoint;

use super::MacInput;
use crate::platform::{Key, PlatformError, PlatformResult, RawInput, SystemCommand, SystemControl};

/// `NX_KEYTYPE_*` auxiliary key codes.
const SOUND_UP: isize = 0;
const SOUND_DOWN: isize = 1;
const BRIGHTNESS_UP: isize = 2;
const BRIGHTNESS_DOWN: isize = 3;
const MUTE: isize = 7;
const PLAY: isize = 16;
const NEXT: isize = 17;
const PREVIOUS: isize = 18;

#[derive(Debug, Default, Clone, Copy)]
pub struct MacSystem;

impl MacSystem {
    pub fn new() -> Self {
        Self
    }
}

fn aux_key(code: isize) -> PlatformResult<()> {
    for down in [true, false] {
        let state: isize = if down { 0xA } else { 0xB };
        let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
            NSEventType::SystemDefined,
            NSPoint::new(0.0, 0.0),
            NSEventModifierFlags(if down { 0xA00 } else { 0xB00 }),
            0.0,
            0,
            None,
            8,
            (code << 16) | (state << 8),
            -1,
        )
        .and_then(|e| e.CGEvent())
        .ok_or_else(|| PlatformError::Os("could not create media key event".into()))?;
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    }
    Ok(())
}

fn osascript(script: &str) -> PlatformResult<()> {
    let status = Command::new("/usr/bin/osascript")
        .args(["-e", script])
        .status()
        .map_err(|e| PlatformError::Os(format!("osascript: {e}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(PlatformError::Os("osascript failed".into()))
    }
}

/// Screenshot path on the Desktop, named like the system's own.
pub(crate) fn screenshot_name(unix_secs: u64) -> String {
    format!("Juvo Screenshot {unix_secs}.png")
}

impl SystemControl for MacSystem {
    fn system(&self, command: SystemCommand) -> PlatformResult<()> {
        match command {
            SystemCommand::VolumeUp => aux_key(SOUND_UP),
            SystemCommand::VolumeDown => aux_key(SOUND_DOWN),
            SystemCommand::Mute => aux_key(MUTE),
            SystemCommand::Unmute => osascript("set volume without output muted"),
            SystemCommand::VolumeSet(n) => {
                osascript(&format!("set volume output volume {}", n.min(100)))
            }
            SystemCommand::BrightnessUp => aux_key(BRIGHTNESS_UP),
            SystemCommand::BrightnessDown => aux_key(BRIGHTNESS_DOWN),
            SystemCommand::PlayPause => aux_key(PLAY),
            SystemCommand::NextTrack => aux_key(NEXT),
            SystemCommand::PreviousTrack => aux_key(PREVIOUS),
            SystemCommand::LockScreen => {
                MacInput::new().key_chord(&[Key::Ctrl, Key::Meta, Key::Char('q')])
            }
            SystemCommand::Screenshot => {
                let home = std::env::var_os("HOME")
                    .ok_or_else(|| PlatformError::NotFound("home folder".into()))?;
                let secs = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let path = std::path::Path::new(&home)
                    .join("Desktop")
                    .join(screenshot_name(secs));
                let status = Command::new("/usr/sbin/screencapture")
                    .arg("-x")
                    .arg(&path)
                    .status()
                    .map_err(|e| PlatformError::Os(format!("screencapture: {e}")))?;
                if status.success() {
                    Ok(())
                } else {
                    Err(PlatformError::PermissionDenied(
                        crate::platform::Permission::ScreenRecording,
                    ))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshot_names() {
        assert_eq!(screenshot_name(42), "Juvo Screenshot 42.png");
    }
}
