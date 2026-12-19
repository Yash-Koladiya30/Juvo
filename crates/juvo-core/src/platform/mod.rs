//! OS abstraction layer.
//!
//! Every OS call Juvo makes goes through the traits in this module. Code above
//! `platform` never talks to the OS directly. Each OS gets an implementation
//! (`macos`, `windows`; added in M1) and tests use `fake::FakePlatform` (feature `fake`).
//!
//! Coordinates are the OS's native global desktop coordinates, origin at the
//! top-left of the primary display, y growing downwards: points on macOS,
//! physical pixels on Windows (Juvo is per-monitor DPI aware). Every module
//! on one OS uses the same space, so trees, frames, overlays and input agree.

#[allow(dead_code)] // used by the OS implementations
pub(crate) mod app_match;
mod apps;
mod capture;
mod error;
#[cfg(any(test, feature = "fake"))]
pub mod fake;
mod geometry;
mod hotkey;
mod input;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub mod keychain;
#[cfg(target_os = "macos")]
pub mod macos;
mod microphone;
#[cfg(not(target_os = "macos"))]
mod no_speech;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod os;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod os_hotkey;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod os_microphone;
mod overlay;
mod permissions;
mod pointer;
mod secrets;
mod system;
mod tree;
#[allow(dead_code)] // used by the OS implementations
pub(crate) mod tree_rules;
#[cfg(any(target_os = "windows", test))]
pub(crate) mod uia_map;
#[cfg(any(target_os = "windows", test))]
#[allow(dead_code)]
pub(crate) mod win_keys;
#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(target_os = "windows")]
pub use self::windows::WinApps as OsApps;
#[cfg(target_os = "windows")]
pub use self::windows::WinPermissions as OsPermissions;
#[cfg(target_os = "windows")]
pub use self::windows::{watch_talk_keys, TALK_KEYS};
pub use apps::{AppControl, AppId, AppInfo, AppRef, WindowId, WindowInfo};
pub use capture::{CaptureTarget, DisplayId, DisplayInfo, Frame, ScreenSource};
pub use error::{PlatformError, PlatformResult};
pub use geometry::{Point, Rect, Size};
pub use hotkey::{GlobalHotkey, HotkeyEvent, HotkeyListener, HotkeyState};
pub use input::{
    Key, MouseButton, RawInput, ScrollDirection, TargetedInput, UserInputEvent, UserInputKind,
    UserInputListener, UserInputMonitor, JUVO_EVENT_TAG,
};
#[cfg(target_os = "macos")]
pub use macos::MacApps as OsApps;
#[cfg(target_os = "macos")]
pub use macos::MacPermissions as OsPermissions;
#[cfg(target_os = "macos")]
pub use macos::MacSpeech as OsSpeech;
/// Fn and Right Option (Right Alt), for talking without the talk key.
#[cfg(target_os = "macos")]
pub use macos::{watch_talk_keys, TALK_KEYS};

/// Hears the talk keys: what they did and when.
pub type TalkKeyListener = Box<dyn Fn(crate::ears::TalkKeyEvent, std::time::Instant) + Send + Sync>;
pub use microphone::{MicEvent, MicListener, MicSession, Microphone};
#[cfg(not(target_os = "macos"))]
pub use no_speech::NoSystemSpeech as OsSpeech;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use os::{NoOverlay, OsPlatform};
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use os_hotkey::OsHotkey;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use os_microphone::OsMicrophone;
pub use overlay::{Overlay, OverlayItem, OverlayScene};
pub use permissions::{Permission, PermissionStatus, Permissions};
pub use pointer::pointer_location;
pub use secrets::{Secret, SecretStore};
pub use system::{SystemCommand, SystemControl};
pub use tree::{
    AccessibilityTree, ElementAction, ElementActionKind, ElementActions, ElementHandle,
    ElementStates, ElementSummary, Role, TreeScope, UiNode,
};

/// Whether the OS keeps this shortcut for itself.
#[cfg(target_os = "macos")]
fn system_uses_hotkey(hotkey: &crate::settings::Hotkey) -> bool {
    macos::system_uses_hotkey(hotkey)
}

/// Windows refuses to register its own shortcuts, so no extra check is needed.
#[cfg(target_os = "windows")]
fn system_uses_hotkey(_: &crate::settings::Hotkey) -> bool {
    false
}

/// Everything Juvo needs from an operating system, as one object.
///
/// Implemented automatically for any type that implements all the parts.
pub trait Platform:
    ScreenSource
    + AccessibilityTree
    + ElementActions
    + RawInput
    + TargetedInput
    + UserInputMonitor
    + AppControl
    + Overlay
    + SecretStore
    + SystemControl
    + Permissions
    + GlobalHotkey
    + Microphone
    + Send
    + Sync
{
}

impl<T> Platform for T where
    T: ScreenSource
        + AccessibilityTree
        + ElementActions
        + RawInput
        + TargetedInput
        + UserInputMonitor
        + AppControl
        + Overlay
        + SecretStore
        + SystemControl
        + Permissions
        + GlobalHotkey
        + Microphone
        + Send
        + Sync
{
}

#[cfg(test)]
mod tests {
    use super::*;

    // Compile-time check that every trait can be used as a trait object.
    #[allow(dead_code, clippy::too_many_arguments)]
    fn object_safe(
        _: &dyn ScreenSource,
        _: &dyn AccessibilityTree,
        _: &dyn ElementActions,
        _: &dyn RawInput,
        _: &dyn TargetedInput,
        _: &dyn UserInputMonitor,
        _: &dyn AppControl,
        _: &dyn Overlay,
        _: &dyn SecretStore,
        _: &dyn SystemControl,
        _: &dyn Permissions,
        _: &dyn GlobalHotkey,
        _: &dyn Microphone,
        _: &dyn Platform,
    ) {
    }
}
