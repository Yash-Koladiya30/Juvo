//! Windows privacy permissions. Only the microphone has a switch; screen
//! capture, accessibility and input listening need none.

use ::windows::core::{w, PCWSTR};
use ::windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use ::windows::Win32::UI::Shell::ShellExecuteW;
use ::windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::platform::{Permission, PermissionStatus, Permissions, PlatformError, PlatformResult};

/// Windows implementation of [`Permissions`].
#[derive(Debug, Default, Clone, Copy)]
pub struct WinPermissions;

impl WinPermissions {
    pub fn new() -> Self {
        Self
    }
}

/// "Microphone access" and "Let desktop apps access your microphone".
const SWITCHES: [PCWSTR; 2] = [
    w!(
        r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone"
    ),
    w!(
        r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone\NonPackaged"
    ),
];

fn is_denied(subkey: PCWSTR) -> bool {
    let mut buf = [0u16; 16];
    let mut size = std::mem::size_of_val(&buf) as u32;
    // SAFETY: the buffer and its byte size match; the result is NUL-terminated.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            w!("Value"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    status.is_ok() && String::from_utf16_lossy(&buf[..len]).eq_ignore_ascii_case("deny")
}

impl Permissions for WinPermissions {
    fn permission_status(&self, permission: Permission) -> PlatformResult<PermissionStatus> {
        Ok(match permission {
            Permission::Microphone if SWITCHES.into_iter().any(is_denied) => {
                PermissionStatus::Denied
            }
            Permission::Microphone => PermissionStatus::Granted,
            _ => PermissionStatus::NotRequired,
        })
    }

    fn request_permission(&self, permission: Permission) -> PlatformResult<()> {
        if permission != Permission::Microphone {
            return Ok(());
        }
        // Windows has no prompt for desktop apps: open the settings page.
        // SAFETY: constant, NUL-terminated strings.
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                w!("ms-settings:privacy-microphone"),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        // Documented: values above 32 mean success.
        if result.0 as usize > 32 {
            Ok(())
        } else {
            Err(PlatformError::Os("could not open settings".into()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_microphone_needs_permission() {
        let p = WinPermissions::new();
        for x in [
            Permission::ScreenRecording,
            Permission::Accessibility,
            Permission::InputMonitoring,
            Permission::SpeechRecognition,
        ] {
            assert_eq!(
                p.permission_status(x).unwrap(),
                PermissionStatus::NotRequired
            );
        }
        assert!(p.permission_status(Permission::Microphone).is_ok());
    }
}
