use serde::{Deserialize, Serialize};

use super::PlatformResult;

/// OS permissions Juvo may need.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Permission {
    ScreenRecording,
    Accessibility,
    Microphone,
    /// Listening for real user input (macOS Input Monitoring).
    InputMonitoring,
    /// The computer's own speech recogniser (macOS Speech Recognition).
    SpeechRecognition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PermissionStatus {
    Granted,
    Denied,
    NotDetermined,
    /// The OS has no such permission (e.g. Screen Recording on Windows).
    NotRequired,
}

impl PermissionStatus {
    pub fn is_usable(self) -> bool {
        matches!(self, Self::Granted | Self::NotRequired)
    }
}

/// Checking and requesting OS permissions (used by onboarding).
pub trait Permissions: Send + Sync {
    fn permission_status(&self, permission: Permission) -> PlatformResult<PermissionStatus>;
    /// Shows the OS prompt or opens the right settings pane.
    fn request_permission(&self, permission: Permission) -> PlatformResult<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usable_statuses() {
        assert!(PermissionStatus::Granted.is_usable());
        assert!(PermissionStatus::NotRequired.is_usable());
        assert!(!PermissionStatus::Denied.is_usable());
        assert!(!PermissionStatus::NotDetermined.is_usable());
    }
}
