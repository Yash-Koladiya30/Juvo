//! Parsing and normalising hotkey strings like `Ctrl+Space`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Modifier {
    Ctrl,
    Alt,
    Shift,
    /// Command on macOS, Windows key on Windows.
    Meta,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkey {
    /// Sorted, without duplicates.
    pub modifiers: Vec<Modifier>,
    /// Canonical key name: `Space`, `A`–`Z`, `0`–`9`, `F1`–`F24`, `Enter`, `Tab`, `Escape`, `Backspace`.
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HotkeyError {
    #[error("hotkey is empty")]
    Empty,
    #[error("unknown key {0:?}")]
    UnknownKey(String),
    #[error("hotkey needs a key, not only modifiers")]
    NoKey,
    #[error("hotkey has more than one key")]
    TooManyKeys,
    #[error("hotkey needs at least one modifier unless it is a function key")]
    NoModifier,
    #[error("Escape is reserved for Stop")]
    Reserved,
}

fn modifier(token: &str) -> Option<Modifier> {
    match token.to_ascii_lowercase().as_str() {
        "ctrl" | "control" => Some(Modifier::Ctrl),
        "alt" | "option" | "opt" => Some(Modifier::Alt),
        "shift" => Some(Modifier::Shift),
        "cmd" | "command" | "meta" | "win" | "super" => Some(Modifier::Meta),
        _ => None,
    }
}

fn key(token: &str) -> Option<String> {
    let lower = token.to_ascii_lowercase();
    let named = match lower.as_str() {
        "space" => Some("Space"),
        "enter" | "return" => Some("Enter"),
        "tab" => Some("Tab"),
        "esc" | "escape" => Some("Escape"),
        "backspace" => Some("Backspace"),
        _ => None,
    };
    if let Some(n) = named {
        return Some(n.to_owned());
    }
    let mut chars = token.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_alphanumeric() {
            return Some(c.to_ascii_uppercase().to_string());
        }
    }
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
        if (1..=24).contains(&n) {
            return Some(format!("F{n}"));
        }
    }
    None
}

impl Hotkey {
    pub fn parse(s: &str) -> Result<Self, HotkeyError> {
        let tokens: Vec<&str> = s
            .split('+')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect();
        if tokens.is_empty() {
            return Err(HotkeyError::Empty);
        }
        let mut modifiers = Vec::new();
        let mut keys = Vec::new();
        for t in tokens {
            if let Some(m) = modifier(t) {
                modifiers.push(m);
            } else {
                keys.push(key(t).ok_or_else(|| HotkeyError::UnknownKey(t.to_owned()))?);
            }
        }
        modifiers.sort();
        modifiers.dedup();
        let key = match keys.len() {
            0 => return Err(HotkeyError::NoKey),
            1 => keys.remove(0),
            _ => return Err(HotkeyError::TooManyKeys),
        };
        if key == "Escape" {
            return Err(HotkeyError::Reserved);
        }
        if modifiers.is_empty() && !key.starts_with('F') {
            return Err(HotkeyError::NoModifier);
        }
        // "F" alone is a letter key, not a function key.
        if modifiers.is_empty() && key == "F" {
            return Err(HotkeyError::NoModifier);
        }
        Ok(Self { modifiers, key })
    }
}

impl std::fmt::Display for Hotkey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for m in &self.modifiers {
            write!(f, "{m:?}+")?;
        }
        f.write_str(&self.key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_default() {
        let h = Hotkey::parse("Ctrl+Space").unwrap();
        assert_eq!(h.modifiers, vec![Modifier::Ctrl]);
        assert_eq!(h.key, "Space");
        assert_eq!(h.to_string(), "Ctrl+Space");
    }

    #[test]
    fn normalises_aliases_order_and_case() {
        let h = Hotkey::parse(" shift + cmd + j ").unwrap();
        assert_eq!(h.to_string(), "Shift+Meta+J");
        assert_eq!(
            Hotkey::parse("Option+Ctrl+Ctrl+f5").unwrap().to_string(),
            "Ctrl+Alt+F5"
        );
    }

    #[test]
    fn function_key_alone_is_ok() {
        assert_eq!(Hotkey::parse("F13").unwrap().to_string(), "F13");
    }

    #[test]
    fn rejects_bad_hotkeys() {
        assert_eq!(Hotkey::parse(""), Err(HotkeyError::Empty));
        assert_eq!(Hotkey::parse("Ctrl+Shift"), Err(HotkeyError::NoKey));
        assert_eq!(Hotkey::parse("Space"), Err(HotkeyError::NoModifier));
        assert_eq!(Hotkey::parse("F"), Err(HotkeyError::NoModifier));
        assert_eq!(Hotkey::parse("Ctrl+A+B"), Err(HotkeyError::TooManyKeys));
        assert_eq!(Hotkey::parse("Ctrl+Esc"), Err(HotkeyError::Reserved));
        assert_eq!(
            Hotkey::parse("Ctrl+F25"),
            Err(HotkeyError::UnknownKey("F25".into()))
        );
        assert!(matches!(
            Hotkey::parse("Ctrl+Pause"),
            Err(HotkeyError::UnknownKey(_))
        ));
    }
}
