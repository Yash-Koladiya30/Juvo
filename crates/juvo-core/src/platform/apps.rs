use serde::{Deserialize, Serialize};

use super::{PlatformResult, Rect};

/// Stable app identifier: bundle id on macOS (`com.apple.TextEdit`),
/// AppUserModelID or executable path on Windows.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AppId(pub String);

/// OS window identifier, valid while the window exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct WindowId(pub u64);

/// How a request names an app: by stable id or by the name the user said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppRef {
    Id(AppId),
    Name(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppInfo {
    pub id: AppId,
    pub name: String,
    pub pid: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowInfo {
    pub id: WindowId,
    pub app: AppId,
    /// Owning process (for targeted input).
    pub pid: u32,
    /// Window title. May contain user content: never log it.
    pub title: String,
    pub bounds: Rect,
    pub focused: bool,
    /// Elevated/admin windows Juvo cannot act on.
    pub elevated: bool,
}

/// Launching, focusing and listing apps and windows.
pub trait AppControl: Send + Sync {
    /// Launches the app (or focuses it if running) and returns it.
    fn launch(&self, app: &AppRef) -> PlatformResult<AppInfo>;
    /// Brings the app to the front.
    fn activate(&self, app: &AppId) -> PlatformResult<()>;
    /// Asks a running app to quit, as its own Quit command would: it may
    /// ask to save first, and nothing is forced. `NotFound` when no running
    /// app has that name; Juvo itself is never one of them.
    fn quit(&self, app: &AppRef) -> PlatformResult<AppInfo>;
    fn running_apps(&self) -> PlatformResult<Vec<AppInfo>>;
    /// On-screen windows, front to back.
    fn windows(&self) -> PlatformResult<Vec<WindowInfo>>;
    fn focused_window(&self) -> PlatformResult<Option<WindowInfo>>;
}
