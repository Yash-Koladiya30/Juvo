//! Checking and asking for macOS privacy permissions.

use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_application_services::{kAXTrustedCheckOptionPrompt, AXIsProcessTrustedWithOptions};
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaType, AVMediaTypeAudio};
use objc2_core_foundation::{CFBoolean, CFDictionary};
use objc2_core_graphics::{
    CGPreflightListenEventAccess, CGPreflightScreenCaptureAccess, CGRequestListenEventAccess,
    CGRequestScreenCaptureAccess,
};

use crate::platform::{Permission, PermissionStatus, Permissions, PlatformError, PlatformResult};

/// macOS implementation of [`Permissions`].
#[derive(Debug, Default, Clone, Copy)]
pub struct MacPermissions;

impl MacPermissions {
    pub fn new() -> Self {
        Self
    }
}

fn audio() -> PlatformResult<&'static AVMediaType> {
    // SAFETY: reading an immutable framework constant.
    unsafe { AVMediaTypeAudio }.ok_or(PlatformError::Unsupported("microphone permission"))
}

/// These checks only say yes or no: macOS does not tell "refused" from
/// "never asked" for them.
fn yes_or_no(granted: bool) -> PermissionStatus {
    if granted {
        PermissionStatus::Granted
    } else {
        PermissionStatus::Denied
    }
}

fn microphone(status: AVAuthorizationStatus) -> PermissionStatus {
    match status {
        AVAuthorizationStatus::Authorized => PermissionStatus::Granted,
        AVAuthorizationStatus::NotDetermined => PermissionStatus::NotDetermined,
        // Refused, or restricted by an administrator.
        _ => PermissionStatus::Denied,
    }
}

impl Permissions for MacPermissions {
    fn permission_status(&self, permission: Permission) -> PlatformResult<PermissionStatus> {
        Ok(match permission {
            Permission::ScreenRecording => yes_or_no(CGPreflightScreenCaptureAccess()),
            Permission::InputMonitoring => yes_or_no(CGPreflightListenEventAccess()),
            // SAFETY: no options means a plain check without a prompt.
            Permission::Accessibility => yes_or_no(unsafe { AXIsProcessTrustedWithOptions(None) }),
            Permission::Microphone => {
                // SAFETY: a valid media type constant.
                microphone(unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio()?) })
            }
            Permission::SpeechRecognition => super::speech_permission(),
        })
    }

    fn request_permission(&self, permission: Permission) -> PlatformResult<()> {
        match permission {
            Permission::ScreenRecording => {
                CGRequestScreenCaptureAccess();
            }
            Permission::InputMonitoring => {
                CGRequestListenEventAccess();
            }
            Permission::Accessibility => {
                // SAFETY: reading an immutable framework constant.
                let key = unsafe { kAXTrustedCheckOptionPrompt };
                let options = CFDictionary::from_slices(&[key], &[CFBoolean::new(true)]);
                // SAFETY: the documented option with a boolean value.
                unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) };
            }
            Permission::Microphone => {
                // The answer is read with `permission_status` on next use.
                let done = RcBlock::new(|_granted: Bool| {});
                // SAFETY: a valid media type; AVFoundation copies the block.
                unsafe {
                    AVCaptureDevice::requestAccessForMediaType_completionHandler(audio()?, &done)
                };
            }
            Permission::SpeechRecognition => super::ask_speech_permission(),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn microphone_statuses() {
        assert_eq!(
            microphone(AVAuthorizationStatus::Authorized),
            PermissionStatus::Granted
        );
        assert_eq!(
            microphone(AVAuthorizationStatus::NotDetermined),
            PermissionStatus::NotDetermined
        );
        for s in [
            AVAuthorizationStatus::Denied,
            AVAuthorizationStatus::Restricted,
        ] {
            assert_eq!(microphone(s), PermissionStatus::Denied);
        }
    }

    #[test]
    fn checking_never_fails() {
        // Checks only; nothing here may show a prompt.
        let p = MacPermissions::new();
        for x in [
            Permission::ScreenRecording,
            Permission::Accessibility,
            Permission::InputMonitoring,
            Permission::Microphone,
            Permission::SpeechRecognition,
        ] {
            assert!(p.permission_status(x).is_ok(), "{x:?}");
        }
    }
}
