//! Keyboard shortcuts macOS keeps for itself (System Settings → Keyboard →
//! Keyboard Shortcuts). Ctrl+Space switches the input source when the user
//! has more than one, as many Hindi typists do; registering it anyway would
//! succeed and then never fire.

use objc2_core_foundation::{CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString};

use super::keys::keycode;
use crate::platform::Key;
use crate::settings::{Hotkey, Modifier};

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn CopySymbolicHotKeys(out: *mut *const CFArray) -> i32;
}

/// Carbon modifier bits.
const CMD: i64 = 1 << 8;
const SHIFT: i64 = 1 << 9;
const ALT: i64 = 1 << 11;
const CTRL: i64 = 1 << 12;

/// One switched-on system shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Shortcut {
    keycode: i64,
    modifiers: i64,
}

fn neutral_key(name: &str) -> Option<Key> {
    Some(match name {
        "Space" => Key::Space,
        "Enter" => Key::Enter,
        "Tab" => Key::Tab,
        "Backspace" => Key::Backspace,
        _ if name.len() == 1 => Key::Char(name.chars().next()?),
        _ => Key::F(name.strip_prefix('F')?.parse().ok()?),
    })
}

fn to_shortcut(h: &Hotkey) -> Option<Shortcut> {
    let modifiers = h.modifiers.iter().fold(0, |m, x| {
        m | match x {
            Modifier::Ctrl => CTRL,
            Modifier::Alt => ALT,
            Modifier::Shift => SHIFT,
            Modifier::Meta => CMD,
        }
    });
    Some(Shortcut {
        keycode: i64::from(keycode(neutral_key(&h.key)?)?),
        modifiers,
    })
}

fn taken(wanted: Shortcut, system: &[Shortcut]) -> bool {
    let only = CMD | SHIFT | ALT | CTRL;
    system
        .iter()
        .any(|s| s.keycode == wanted.keycode && s.modifiers & only == wanted.modifiers)
}

fn system_shortcuts() -> Vec<Shortcut> {
    let mut raw: *const CFArray = std::ptr::null();
    // SAFETY: the call fills `raw` with an array we own, or leaves it null.
    let status = unsafe { CopySymbolicHotKeys(&mut raw) };
    let Some(ptr) = std::ptr::NonNull::new(raw.cast_mut()) else {
        return Vec::new();
    };
    // SAFETY: "Copy" functions hand over one reference, released on drop.
    let array: CFRetained<CFArray> = unsafe { CFRetained::from_raw(ptr) };
    if status != 0 {
        return Vec::new();
    }
    // SAFETY: documented to hold dictionaries keyed by these strings.
    let dicts = unsafe { array.cast_unchecked::<CFDictionary>() };
    let code_key = CFString::from_static_str("kHISymbolicHotKeyCode");
    let mods_key = CFString::from_static_str("kHISymbolicHotKeyModifiers");
    let enabled_key = CFString::from_static_str("kHISymbolicHotKeyEnabled");
    dicts
        .iter()
        .filter_map(|d| {
            // SAFETY: the values are CF objects; each is type-checked below.
            let d = unsafe { d.cast_unchecked::<CFString, objc2_core_foundation::CFType>() };
            let on = d.get(&enabled_key)?.downcast_ref::<CFBoolean>()?.as_bool();
            let number = |k: &CFString| d.get(k)?.downcast_ref::<CFNumber>()?.as_i64();
            on.then_some(Shortcut {
                keycode: number(&code_key)?,
                modifiers: number(&mods_key)?,
            })
        })
        .collect()
}

/// Whether a switched-on macOS shortcut already uses `h`.
pub fn system_uses_hotkey(h: &Hotkey) -> bool {
    to_shortcut(h).is_some_and(|s| taken(s, &system_shortcuts()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_key_and_modifiers_exactly() {
        let ctrl_space = to_shortcut(&Hotkey::parse("Ctrl+Space").unwrap()).unwrap();
        assert_eq!(
            ctrl_space,
            Shortcut {
                keycode: 49,
                modifiers: CTRL
            }
        );
        let input_source = Shortcut {
            keycode: 49,
            modifiers: CTRL,
        };
        let spotlight = Shortcut {
            keycode: 49,
            modifiers: CMD,
        };
        assert!(taken(ctrl_space, &[spotlight, input_source]));
        assert!(!taken(ctrl_space, &[spotlight]));
        assert!(!taken(ctrl_space, &[]));
    }

    #[test]
    fn ignores_unrelated_modifier_bits() {
        let f5 = to_shortcut(&Hotkey::parse("F5").unwrap()).unwrap();
        // The fn key sets a bit no hotkey setting can express.
        let with_fn = Shortcut {
            keycode: f5.keycode,
            modifiers: 1 << 17,
        };
        assert!(taken(f5, &[with_fn]));
    }

    #[test]
    fn every_key_name_is_understood() {
        for k in ["A", "0", "F1", "F20", "Enter", "Tab", "Backspace"] {
            let h = Hotkey::parse(&format!("Ctrl+{k}")).unwrap();
            assert!(to_shortcut(&h).is_some(), "{k}");
        }
    }

    #[test]
    #[ignore = "depends on this Mac's shortcut settings; run manually"]
    fn mac_shortcuts_smoke() {
        eprintln!("{} system shortcuts are on", system_shortcuts().len());
        for k in ["Cmd+Space", "Ctrl+Space", "Ctrl+Alt+Shift+J"] {
            let used = system_uses_hotkey(&Hotkey::parse(k).unwrap());
            eprintln!("{k}: {}", if used { "taken" } else { "free" });
        }
    }
}
