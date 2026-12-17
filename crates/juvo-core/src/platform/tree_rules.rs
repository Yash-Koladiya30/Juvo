//! Tree-reading rules shared by every OS implementation.

use super::Role;

/// Whether `AXValue` may be read for this element. Never for secure fields
/// or anything inside one; only for roles where the value is meaningful.
pub fn may_read_value(role: &Role, secure: bool, inside_secure: bool) -> bool {
    if secure || inside_secure || *role == Role::SecureField {
        return false;
    }
    matches!(
        role,
        Role::TextField
            | Role::TextArea
            | Role::ComboBox
            | Role::Slider
            | Role::StaticText
            | Role::Cell
            | Role::CheckBox
            | Role::RadioButton
            | Role::Switch
    )
}

/// Picks the accessible name: title, then description, then placeholder.
pub fn pick_name(
    title: Option<String>,
    description: Option<String>,
    placeholder: Option<String>,
) -> String {
    [title, description, placeholder]
        .into_iter()
        .flatten()
        .map(|s| s.trim().to_owned())
        .find(|s| !s.is_empty())
        .unwrap_or_default()
}

/// Caps any string read from another app so one huge text area cannot
/// bloat a snapshot. Cuts on a character boundary.
pub fn cap_text(s: String, max_chars: usize) -> String {
    match s.char_indices().nth(max_chars) {
        Some((i, _)) => {
            let mut t = s[..i].to_owned();
            t.push('…');
            t
        }
        None => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_never_read_from_secure_fields() {
        assert!(!may_read_value(&Role::SecureField, false, false));
        assert!(!may_read_value(&Role::TextField, true, false));
        assert!(!may_read_value(&Role::StaticText, false, true));
        assert!(may_read_value(&Role::TextField, false, false));
        assert!(!may_read_value(&Role::Button, false, false));
    }

    #[test]
    fn names_and_caps() {
        assert_eq!(
            pick_name(Some("  ".into()), Some("Search".into()), None),
            "Search"
        );
        assert_eq!(pick_name(None, None, Some("Email".into())), "Email");
        assert_eq!(pick_name(None, None, None), "");
        assert_eq!(cap_text("héllo".into(), 3), "hél…");
        assert_eq!(cap_text("hi".into(), 3), "hi");
    }
}
