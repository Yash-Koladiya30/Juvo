use super::Permission;

/// Errors from the OS layer. Messages must never contain screen content,
/// typed text or secrets.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlatformError {
    #[error("permission not granted: {0:?}")]
    PermissionDenied(Permission),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("element no longer exists")]
    ElementGone,
    #[error("element does not support {0}")]
    ActionUnsupported(&'static str),
    #[error("not supported on this platform: {0}")]
    Unsupported(&'static str),
    #[error("this hotkey is already used by the system or another app")]
    HotkeyTaken,
    #[error("timed out")]
    Timeout,
    #[error("os error: {0}")]
    Os(String),
}

pub type PlatformResult<T> = Result<T, PlatformError>;
