//! `GlobalHotkey` for macOS and Windows on the `global-hotkey` crate
//! (RegisterEventHotKey / RegisterHotKey). Needs no OS permission: the
//! system reports only this one key, never anything else the user types.

use std::sync::{Arc, Mutex, Once, OnceLock};
use std::time::Instant;

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{Error as HkError, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

use super::{
    GlobalHotkey, HotkeyEvent, HotkeyListener, HotkeyState, PlatformError, PlatformResult,
};
use crate::settings::{Hotkey, Modifier};

struct Active {
    id: u32,
    listener: Arc<HotkeyListener>,
}

/// The crate allows one event handler per process, so the current listener
/// lives here rather than in [`OsHotkey`].
static ACTIVE: OnceLock<Mutex<Option<Active>>> = OnceLock::new();

fn active() -> std::sync::MutexGuard<'static, Option<Active>> {
    ACTIVE
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn install_handler() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        GlobalHotKeyEvent::set_event_handler(Some(|e: GlobalHotKeyEvent| {
            let at = Instant::now();
            // Clone out so a listener may change the hotkey.
            let listener = active()
                .as_ref()
                .filter(|a| a.id == e.id)
                .map(|a| a.listener.clone());
            let Some(listener) = listener else { return };
            let state = match e.state {
                HotKeyState::Pressed => HotkeyState::Pressed,
                HotKeyState::Released => HotkeyState::Released,
            };
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                listener(HotkeyEvent { state, at })
            }));
        }));
    });
}

/// The real system-wide hotkey. Create and change it on the main thread.
pub struct OsHotkey {
    manager: GlobalHotKeyManager,
    current: Mutex<Option<HotKey>>,
}

// SAFETY: the manager holds an OS window or handler reference that is only
// used behind `current`'s lock; the trait requires main-thread calls.
unsafe impl Send for OsHotkey {}
// SAFETY: as above.
unsafe impl Sync for OsHotkey {}

impl OsHotkey {
    pub fn new() -> PlatformResult<Self> {
        install_handler();
        Ok(Self {
            manager: GlobalHotKeyManager::new().map_err(map_error)?,
            current: Mutex::new(None),
        })
    }
}

fn map_error(e: HkError) -> PlatformError {
    match e {
        HkError::AlreadyRegistered(_) => PlatformError::HotkeyTaken,
        HkError::FailedToRegister(_) => PlatformError::Os("could not set the hotkey".into()),
        _ => PlatformError::Os("hotkey error".into()),
    }
}

fn code(key: &str) -> Option<Code> {
    let name = match key {
        "Space" | "Enter" | "Tab" | "Backspace" => key.to_owned(),
        _ if key.len() == 1 => {
            let c = key.chars().next()?;
            if c.is_ascii_digit() {
                format!("Digit{c}")
            } else {
                format!("Key{c}")
            }
        }
        // F1 to F24.
        _ => key.to_owned(),
    };
    name.parse().ok()
}

fn convert(h: &Hotkey) -> Option<HotKey> {
    let mut mods = Modifiers::empty();
    for m in &h.modifiers {
        mods |= match m {
            Modifier::Ctrl => Modifiers::CONTROL,
            Modifier::Alt => Modifiers::ALT,
            Modifier::Shift => Modifiers::SHIFT,
            Modifier::Meta => Modifiers::META,
        };
    }
    Some(HotKey::new(Some(mods), code(&h.key)?))
}

impl GlobalHotkey for OsHotkey {
    fn set_hotkey(&self, hotkey: &Hotkey, listener: HotkeyListener) -> PlatformResult<()> {
        let new = convert(hotkey).ok_or(PlatformError::Unsupported("this hotkey"))?;
        let mut current = self.current.lock().unwrap_or_else(|e| e.into_inner());
        if *current != Some(new) {
            if super::system_uses_hotkey(hotkey) {
                return Err(PlatformError::HotkeyTaken);
            }
            // Take the new one first, so a failure leaves the old one working.
            self.manager.register(new).map_err(map_error)?;
            if let Some(old) = current.replace(new) {
                let _ = self.manager.unregister(old);
            }
        }
        *active() = Some(Active {
            id: new.id(),
            listener: Arc::new(listener),
        });
        Ok(())
    }

    fn clear_hotkey(&self) -> PlatformResult<()> {
        *active() = None;
        let mut current = self.current.lock().unwrap_or_else(|e| e.into_inner());
        match current.take() {
            Some(old) => self.manager.unregister(old).map_err(map_error),
            None => Ok(()),
        }
    }
}

impl Drop for OsHotkey {
    fn drop(&mut self) {
        let _ = self.clear_hotkey();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Only the conversion is tested here: registering would take over a real
    // key on the machine running the tests.

    #[test]
    fn every_hotkey_the_settings_accept_converts() {
        let mut keys: Vec<String> = ["Space", "Enter", "Tab", "Backspace"]
            .map(String::from)
            .to_vec();
        keys.extend(('A'..='Z').map(String::from));
        keys.extend(('0'..='9').map(String::from));
        keys.extend((1..=24).map(|n| format!("F{n}")));
        for k in keys {
            let h = Hotkey::parse(&format!("Ctrl+{k}")).unwrap();
            assert!(convert(&h).is_some(), "{k}");
        }
    }

    #[test]
    fn modifiers_are_kept() {
        let h = convert(&Hotkey::parse("Ctrl+Alt+Shift+Cmd+J").unwrap()).unwrap();
        assert_eq!(
            h.mods,
            Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT | Modifiers::META
        );
        assert_eq!(h.key, Code::KeyJ);
        let default = convert(&Hotkey::parse("Ctrl+Space").unwrap()).unwrap();
        assert_eq!(
            (default.mods, default.key),
            (Modifiers::CONTROL, Code::Space)
        );
        assert_ne!(default.id(), h.id());
    }
}
