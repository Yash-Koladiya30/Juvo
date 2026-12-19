//! The real operating system as one [`Platform`](super::Platform): every
//! part is the OS implementation, joined by plain delegation.

use super::keychain::KeychainSecretStore;
#[cfg(target_os = "macos")]
use super::macos::{
    MacAccessibility as Tree, MacInput as Input, MacInputMonitor as Monitor,
    MacScreenSource as Screen, MacSystem as System,
};
#[cfg(target_os = "windows")]
use super::windows::{
    WinAccessibility as Tree, WinInput as Input, WinInputMonitor as Monitor,
    WinScreenSource as Screen, WinSystem as System,
};
use super::{
    AccessibilityTree, AppControl, AppId, AppInfo, AppRef, CaptureTarget, DisplayInfo,
    ElementAction, ElementActions, ElementHandle, ElementSummary, Frame, GlobalHotkey,
    HotkeyListener, Key, MicListener, MicSession, Microphone, MouseButton, OsApps, OsMicrophone,
    OsPermissions, Overlay, OverlayScene, Permission, PermissionStatus, Permissions, PlatformError,
    PlatformResult, Point, RawInput, ScreenSource, ScrollDirection, Secret, SecretStore,
    SystemCommand, SystemControl, TargetedInput, TreeScope, UiNode, UserInputListener,
    UserInputMonitor, WindowInfo,
};
use crate::settings::Hotkey;

/// Draws nothing. Used until the app's overlay window exists.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoOverlay;

impl Overlay for NoOverlay {
    fn show_overlay(&self, _: &OverlayScene) -> PlatformResult<()> {
        Ok(())
    }

    fn clear_overlay(&self) -> PlatformResult<()> {
        Ok(())
    }
}

/// This computer.
pub struct OsPlatform {
    screen: Screen,
    tree: Tree,
    input: Input,
    monitor: Monitor,
    apps: OsApps,
    system: System,
    permissions: OsPermissions,
    secrets: KeychainSecretStore,
    microphone: OsMicrophone,
    overlay: Box<dyn Overlay>,
}

impl OsPlatform {
    /// `overlay` draws the Focus Halo and Teach marks; the app provides it
    /// because it owns the windows.
    pub fn new(overlay: Box<dyn Overlay>) -> Self {
        Self {
            screen: Screen::new(),
            tree: Tree::new(),
            input: Input::new(),
            monitor: Monitor::new(),
            apps: OsApps::new(),
            system: System::new(),
            permissions: OsPermissions::new(),
            secrets: KeychainSecretStore::new(super::keychain::SERVICE),
            microphone: OsMicrophone::new(),
            overlay,
        }
    }
}

impl ScreenSource for OsPlatform {
    fn displays(&self) -> PlatformResult<Vec<DisplayInfo>> {
        self.screen.displays()
    }

    fn capture(&self, target: CaptureTarget) -> PlatformResult<Frame> {
        self.screen.capture(target)
    }
}

impl AccessibilityTree for OsPlatform {
    fn snapshot(&self, scope: &TreeScope) -> PlatformResult<UiNode> {
        self.tree.snapshot(scope)
    }

    fn describe(&self, element: ElementHandle) -> PlatformResult<ElementSummary> {
        self.tree.describe(element)
    }
}

impl ElementActions for OsPlatform {
    fn perform(&self, element: ElementHandle, action: &ElementAction) -> PlatformResult<()> {
        self.tree.perform(element, action)
    }
}

impl RawInput for OsPlatform {
    fn move_pointer(&self, to: Point) -> PlatformResult<()> {
        self.input.move_pointer(to)
    }

    fn click(&self, at: Point, button: MouseButton, count: u8) -> PlatformResult<()> {
        self.input.click(at, button, count)
    }

    fn scroll(&self, at: Point, direction: ScrollDirection, amount: u32) -> PlatformResult<()> {
        self.input.scroll(at, direction, amount)
    }

    fn key_chord(&self, keys: &[Key]) -> PlatformResult<()> {
        self.input.key_chord(keys)
    }

    fn type_text(&self, text: &str) -> PlatformResult<()> {
        self.input.type_text(text)
    }

    fn release_all(&self) -> PlatformResult<()> {
        self.input.release_all()
    }
}

impl TargetedInput for OsPlatform {
    fn targeted_click(
        &self,
        pid: u32,
        at: Point,
        button: MouseButton,
        count: u8,
    ) -> PlatformResult<()> {
        self.input.targeted_click(pid, at, button, count)
    }

    fn targeted_scroll(
        &self,
        pid: u32,
        at: Point,
        direction: ScrollDirection,
        amount: u32,
    ) -> PlatformResult<()> {
        self.input.targeted_scroll(pid, at, direction, amount)
    }

    fn targeted_key_chord(&self, pid: u32, keys: &[Key]) -> PlatformResult<()> {
        self.input.targeted_key_chord(pid, keys)
    }

    fn targeted_type_text(&self, pid: u32, text: &str) -> PlatformResult<()> {
        self.input.targeted_type_text(pid, text)
    }
}

impl UserInputMonitor for OsPlatform {
    fn set_user_input_listener(&self, listener: UserInputListener) -> PlatformResult<()> {
        self.monitor.set_user_input_listener(listener)
    }

    fn clear_user_input_listener(&self) -> PlatformResult<()> {
        self.monitor.clear_user_input_listener()
    }
}

impl AppControl for OsPlatform {
    fn launch(&self, app: &AppRef) -> PlatformResult<AppInfo> {
        self.apps.launch(app)
    }

    fn activate(&self, app: &AppId) -> PlatformResult<()> {
        self.apps.activate(app)
    }

    fn quit(&self, app: &AppRef) -> PlatformResult<AppInfo> {
        self.apps.quit(app)
    }

    fn running_apps(&self) -> PlatformResult<Vec<AppInfo>> {
        self.apps.running_apps()
    }

    fn windows(&self) -> PlatformResult<Vec<WindowInfo>> {
        self.apps.windows()
    }

    fn focused_window(&self) -> PlatformResult<Option<WindowInfo>> {
        self.apps.focused_window()
    }
}

impl Overlay for OsPlatform {
    fn show_overlay(&self, scene: &OverlayScene) -> PlatformResult<()> {
        self.overlay.show_overlay(scene)
    }

    fn clear_overlay(&self) -> PlatformResult<()> {
        self.overlay.clear_overlay()
    }
}

impl SecretStore for OsPlatform {
    fn get_secret(&self, key: &str) -> PlatformResult<Option<Secret>> {
        self.secrets.get_secret(key)
    }

    fn set_secret(&self, key: &str, value: &Secret) -> PlatformResult<()> {
        self.secrets.set_secret(key, value)
    }

    fn delete_secret(&self, key: &str) -> PlatformResult<()> {
        self.secrets.delete_secret(key)
    }
}

impl SystemControl for OsPlatform {
    fn system(&self, command: SystemCommand) -> PlatformResult<()> {
        self.system.system(command)
    }
}

impl Permissions for OsPlatform {
    fn permission_status(&self, permission: Permission) -> PlatformResult<PermissionStatus> {
        self.permissions.permission_status(permission)
    }

    fn request_permission(&self, permission: Permission) -> PlatformResult<()> {
        self.permissions.request_permission(permission)
    }
}

impl Microphone for OsPlatform {
    fn open_microphone(&self, listener: MicListener) -> PlatformResult<MicSession> {
        self.microphone.open_microphone(listener)
    }
}

/// The talk key belongs to the app, which must take it on the main thread
/// (`OsHotkey`); nothing that works through this object may change it.
impl GlobalHotkey for OsPlatform {
    fn set_hotkey(&self, _: &Hotkey, _: HotkeyListener) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("the app owns the talk key"))
    }

    fn clear_hotkey(&self) -> PlatformResult<()> {
        Err(PlatformError::Unsupported("the app owns the talk key"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Platform;

    #[test]
    fn this_computer_is_a_whole_platform() {
        fn whole(_: &dyn Platform) {}
        let os = OsPlatform::new(Box::new(NoOverlay));
        whole(&os);
        // Read-only calls only: nothing here touches the mouse or keyboard.
        assert!(os.show_overlay(&OverlayScene::default()).is_ok());
        assert_eq!(
            os.clear_hotkey(),
            Err(PlatformError::Unsupported("the app owns the talk key"))
        );
    }
}
