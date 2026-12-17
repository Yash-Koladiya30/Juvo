//! Pure mapping rules from macOS accessibility (AX) vocabulary to Juvo's
//! platform-neutral roles and actions. No FFI here, so it is tested on any OS.

use crate::platform::{ElementActionKind, Role};

/// Maps an `AXRole` (+ optional `AXSubrole`) to a [`Role`].
pub fn map_role(role: &str, subrole: Option<&str>) -> Role {
    match (role, subrole) {
        ("AXTextField", Some("AXSecureTextField")) => Role::SecureField,
        ("AXCheckBox", Some("AXSwitch")) => Role::Switch,
        ("AXWindow" | "AXSheet" | "AXDrawer", _) => Role::Window,
        ("AXButton" | "AXMenuButton" | "AXDisclosureTriangle" | "AXIncrementor", _) => Role::Button,
        ("AXCheckBox", _) => Role::CheckBox,
        ("AXRadioButton", _) => Role::RadioButton,
        ("AXTextField" | "AXSearchField", _) => Role::TextField,
        ("AXTextArea", _) => Role::TextArea,
        ("AXLink", _) => Role::Link,
        ("AXMenuBar", _) => Role::MenuBar,
        ("AXMenu", _) => Role::Menu,
        ("AXMenuItem" | "AXMenuBarItem", _) => Role::MenuItem,
        ("AXComboBox" | "AXPopUpButton", _) => Role::ComboBox,
        ("AXList" | "AXOutline", _) => Role::List,
        ("AXRow", Some("AXOutlineRow")) => Role::ListItem,
        ("AXTable" | "AXBrowser" | "AXGrid", _) => Role::Table,
        ("AXRow", _) => Role::Row,
        ("AXCell", _) => Role::Cell,
        ("AXTabGroup", _) => Role::TabList,
        ("AXSlider" | "AXValueIndicator", _) => Role::Slider,
        ("AXScrollArea", _) => Role::ScrollArea,
        ("AXToolbar", _) => Role::Toolbar,
        ("AXImage", _) => Role::Image,
        ("AXStaticText" | "AXHeading", _) => Role::StaticText,
        ("AXGroup" | "AXSplitGroup" | "AXLayoutArea" | "AXWebArea" | "AXApplication", _) => {
            Role::Group
        }
        (raw, _) => Role::Other(raw.to_owned()),
    }
}

/// A radio button inside a tab group is a tab.
pub fn refine_with_parent(role: Role, parent: Option<&Role>) -> Role {
    match (role, parent) {
        (Role::RadioButton, Some(Role::TabList)) => Role::Tab,
        (r, _) => r,
    }
}

/// Which attributes are worth checking for settability on this role.
/// Each check is an IPC round trip, so only ask where it matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SettableQuery {
    pub value: bool,
    pub focused: bool,
    pub selected: bool,
    pub expanded: bool,
}

pub fn settable_query(role: &Role) -> SettableQuery {
    let text_like = matches!(role, Role::TextField | Role::TextArea | Role::ComboBox);
    SettableQuery {
        value: text_like || matches!(role, Role::Slider | Role::SecureField),
        focused: text_like || matches!(role, Role::SecureField | Role::List | Role::Table),
        selected: matches!(role, Role::Row | Role::ListItem | Role::Tab | Role::Cell),
        expanded: matches!(role, Role::ListItem | Role::Row | Role::ComboBox),
    }
}

/// Settability answers for the attributes that were asked about.
pub type Settable = SettableQuery;

/// Builds the supported action list from `AXActionNames` and settable attributes.
pub fn map_actions(ax_actions: &[&str], settable: Settable) -> Vec<ElementActionKind> {
    use ElementActionKind::*;
    let mut out = Vec::new();
    let mut add = |k: ElementActionKind| {
        if !out.contains(&k) {
            out.push(k);
        }
    };
    for a in ax_actions {
        match *a {
            "AXPress" | "AXConfirm" | "AXPick" => add(Press),
            "AXShowMenu" => add(Expand),
            "AXScrollToVisible" => add(ScrollIntoView),
            _ => {}
        }
    }
    if settable.focused {
        add(Focus);
    }
    if settable.value {
        add(SetValue);
    }
    if settable.selected {
        add(Select);
    }
    if settable.expanded {
        add(Expand);
        add(Collapse);
    }
    out
}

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

/// Roles whose `AXValue` is a 0/1 checked state rather than text.
pub fn value_is_checked_state(role: &Role) -> bool {
    matches!(role, Role::CheckBox | Role::RadioButton | Role::Switch)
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
    use ElementActionKind::*;

    #[test]
    fn roles() {
        assert_eq!(
            map_role("AXTextField", Some("AXSecureTextField")),
            Role::SecureField
        );
        assert_eq!(map_role("AXTextField", None), Role::TextField);
        assert_eq!(map_role("AXCheckBox", Some("AXSwitch")), Role::Switch);
        assert_eq!(map_role("AXPopUpButton", None), Role::ComboBox);
        assert_eq!(map_role("AXRow", Some("AXOutlineRow")), Role::ListItem);
        assert_eq!(map_role("AXRow", Some("AXTableRow")), Role::Row);
        assert_eq!(map_role("AXSheet", None), Role::Window);
        assert_eq!(
            map_role("AXSplitter", None),
            Role::Other("AXSplitter".into())
        );
    }

    #[test]
    fn tabs_from_parent() {
        assert_eq!(
            refine_with_parent(Role::RadioButton, Some(&Role::TabList)),
            Role::Tab
        );
        assert_eq!(
            refine_with_parent(Role::RadioButton, Some(&Role::Group)),
            Role::RadioButton
        );
    }

    #[test]
    fn actions_from_names_and_settables() {
        let a = map_actions(&["AXPress", "AXShowMenu", "AXRaise"], Settable::default());
        assert_eq!(a, vec![Press, Expand]);
        let s = Settable {
            value: true,
            focused: true,
            ..Default::default()
        };
        assert_eq!(map_actions(&["AXConfirm"], s), vec![Press, Focus, SetValue]);
        let e = Settable {
            expanded: true,
            ..Default::default()
        };
        assert_eq!(map_actions(&["AXShowMenu"], e), vec![Expand, Collapse]);
    }

    #[test]
    fn settable_queries_are_targeted() {
        assert!(settable_query(&Role::TextField).value);
        assert!(!settable_query(&Role::Button).value);
        assert!(settable_query(&Role::Tab).selected);
        assert_eq!(settable_query(&Role::StaticText), SettableQuery::default());
    }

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
