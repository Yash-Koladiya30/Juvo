//! System commands on Windows: virtual media keys, Core Audio for exact
//! volume and unmute, LockWorkStation, and Win+PrintScreen screenshots
//! (saved to Pictures\Screenshots by Windows).

use ::windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use ::windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use ::windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use ::windows::Win32::System::Shutdown::LockWorkStation;

use super::WinInput;
use crate::platform::win_keys::VK_LWIN;
use crate::platform::{PlatformError, PlatformResult, SystemCommand, SystemControl};

const VK_VOLUME_MUTE: u16 = 0xAD;
const VK_VOLUME_DOWN: u16 = 0xAE;
const VK_VOLUME_UP: u16 = 0xAF;
const VK_MEDIA_NEXT: u16 = 0xB0;
const VK_MEDIA_PREV: u16 = 0xB1;
const VK_MEDIA_PLAY_PAUSE: u16 = 0xB3;
const VK_SNAPSHOT: u16 = 0x2C;

#[derive(Debug, Default, Clone, Copy)]
pub struct WinSystem;

impl WinSystem {
    pub fn new() -> Self {
        Self
    }
}

fn os(context: &'static str) -> impl Fn(::windows::core::Error) -> PlatformError {
    move |e| PlatformError::Os(format!("{context}: 0x{:08X}", e.code().0))
}

fn endpoint_volume() -> PlatformResult<IAudioEndpointVolume> {
    // SAFETY: COM init is idempotent; standard Core Audio activation.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(os("MMDeviceEnumerator"))?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(os("default audio device"))?;
        device
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .map_err(os("endpoint volume"))
    }
}

impl SystemControl for WinSystem {
    fn system(&self, command: SystemCommand) -> PlatformResult<()> {
        let input = WinInput::new();
        match command {
            SystemCommand::VolumeUp => input.virtual_key(VK_VOLUME_UP),
            SystemCommand::VolumeDown => input.virtual_key(VK_VOLUME_DOWN),
            SystemCommand::Mute => input.virtual_key(VK_VOLUME_MUTE),
            SystemCommand::PlayPause => input.virtual_key(VK_MEDIA_PLAY_PAUSE),
            SystemCommand::NextTrack => input.virtual_key(VK_MEDIA_NEXT),
            SystemCommand::PreviousTrack => input.virtual_key(VK_MEDIA_PREV),
            SystemCommand::Unmute => {
                let v = endpoint_volume()?;
                // SAFETY: valid interface; null event context.
                unsafe { v.SetMute(false, std::ptr::null()) }.map_err(os("SetMute"))
            }
            SystemCommand::VolumeSet(n) => {
                let v = endpoint_volume()?;
                let level = f32::from(n.min(100)) / 100.0;
                // SAFETY: valid interface; level in 0..=1; null event context.
                unsafe { v.SetMasterVolumeLevelScalar(level, std::ptr::null()) }
                    .map_err(os("SetMasterVolume"))
            }
            SystemCommand::BrightnessUp | SystemCommand::BrightnessDown => Err(
                PlatformError::Unsupported("brightness control on Windows desktops"),
            ),
            // SAFETY: no arguments; locks the session.
            SystemCommand::LockScreen => {
                unsafe { LockWorkStation() }.map_err(os("LockWorkStation"))
            }
            SystemCommand::Screenshot => input.virtual_chord(&[VK_LWIN, VK_SNAPSHOT]),
        }
    }
}
