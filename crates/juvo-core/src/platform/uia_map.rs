//! Pure mapping rules from Windows UI Automation vocabulary to Juvo's
//! neutral roles and actions. No FFI, so it is tested on every OS.

use super::{ElementActionKind, Role};

/// `UIA_*ControlTypeId` values used below.
pub mod control {
    pub const BUTTON: i32 = 50000;
    pub const CHECK_BOX: i32 = 50002;
    pub const COMBO_BOX: i32 = 50003;
    pub const EDIT: i32 = 50004;
    pub const HYPERLINK: i32 = 50005;
    pub const IMAGE: i32 = 50006;
    pub const LIST_ITEM: i32 = 50007;
    pub const LIST: i32 = 50008;
    pub const MENU: i32 = 50009;
    pub const MENU_BAR: i32 = 50010;
    pub const MENU_ITEM: i32 = 50011;
    pub const RADIO_BUTTON: i32 = 50013;
    pub const SLIDER: i32 = 50015;
    pub const TAB: i32 = 50018;
    pub const TAB_ITEM: i32 = 50019;
    pub const TEXT: i32 = 50020;
    pub const TOOL_BAR: i32 = 50021;
    pub const TREE: i32 = 50023;
    pub const TREE_ITEM: i32 = 50024;
    pub const CUSTOM: i32 = 50025;
    pub const GROUP: i32 = 50026;
    pub const DATA_GRID: i32 = 50028;
    pub const DATA_ITEM: i32 = 50029;
    pub const DOCUMENT: i32 = 50030;
    pub const SPLIT_BUTTON: i32 = 50031;
    pub const WINDOW: i32 = 50032;
    pub const PANE: i32 = 50033;
    pub const TABLE: i32 = 50036;
}

pub fn map_control_type(id: i32, is_password: bool) -> Role {
    use control::*;
    if is_password {
        return Role::SecureField;
    }
    match id {
        BUTTON | SPLIT_BUTTON => Role::Button,
        CHECK_BOX => Role::CheckBox,
        COMBO_BOX => Role::ComboBox,
        EDIT => Role::TextField,
        DOCUMENT => Role::TextArea,
        HYPERLINK => Role::Link,
        IMAGE => Role::Image,
        LIST | TREE => Role::List,
        LIST_ITEM | TREE_ITEM => Role::ListItem,
        MENU => Role::Menu,
        MENU_BAR => Role::MenuBar,
        MENU_ITEM => Role::MenuItem,
        RADIO_BUTTON => Role::RadioButton,
        SLIDER => Role::Slider,
        TAB => Role::TabList,
        TAB_ITEM => Role::Tab,
        TEXT => Role::StaticText,
        TOOL_BAR => Role::Toolbar,
        DATA_GRID | TABLE => Role::Table,
        DATA_ITEM => Role::Row,
        WINDOW => Role::Window,
        GROUP | PANE | CUSTOM => Role::Group,
        other => Role::Other(format!("uia:{other}")),
    }
}

/// Which control patterns an element offers (from cached availability properties).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Patterns {
    pub invoke: bool,
    pub toggle: bool,
    pub value: bool,
    pub value_read_only: bool,
    pub selection_item: bool,
    pub expand_collapse: bool,
    pub scroll_item: bool,
    pub scroll: bool,
    pub legacy_default_action: bool,
    pub keyboard_focusable: bool,
}

pub fn map_patterns(p: Patterns) -> Vec<ElementActionKind> {
    use ElementActionKind::*;
    let mut out = Vec::new();
    if p.invoke || p.toggle || p.legacy_default_action {
        out.push(Press);
    }
    if p.keyboard_focusable {
        out.push(Focus);
    }
    if p.value && !p.value_read_only {
        out.push(SetValue);
    }
    if p.selection_item {
        out.push(Select);
    }
    if p.expand_collapse {
        out.push(Expand);
        out.push(Collapse);
    }
    if p.scroll_item {
        out.push(ScrollIntoView);
    }
    if p.scroll {
        out.push(Scroll);
    }
    out
}

/// How `Press` is carried out, in order of preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PressVia {
    Invoke,
    Toggle,
    LegacyDefaultAction,
}

pub fn press_via(p: Patterns) -> Option<PressVia> {
    if p.invoke {
        Some(PressVia::Invoke)
    } else if p.toggle {
        Some(PressVia::Toggle)
    } else if p.legacy_default_action {
        Some(PressVia::LegacyDefaultAction)
    } else {
        None
    }
}

/// `ToggleState` (0 off, 1 on, 2 indeterminate) → checked.
pub fn toggle_checked(state: i32) -> Option<bool> {
    match state {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// `ExpandCollapseState` (0 collapsed, 1 expanded, 2 partial, 3 leaf) → expanded.
pub fn expanded_state(state: i32) -> Option<bool> {
    match state {
        0 => Some(false),
        1 | 2 => Some(true),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ElementActionKind::*;

    #[test]
    fn roles() {
        assert_eq!(map_control_type(control::EDIT, false), Role::TextField);
        assert_eq!(map_control_type(control::EDIT, true), Role::SecureField);
        assert_eq!(map_control_type(control::TAB_ITEM, false), Role::Tab);
        assert_eq!(map_control_type(control::TREE_ITEM, false), Role::ListItem);
        assert_eq!(map_control_type(control::PANE, false), Role::Group);
        assert_eq!(
            map_control_type(50038, false),
            Role::Other("uia:50038".into())
        );
    }

    #[test]
    fn actions() {
        let p = Patterns {
            invoke: true,
            keyboard_focusable: true,
            ..Default::default()
        };
        assert_eq!(map_patterns(p), vec![Press, Focus]);
        let ro = Patterns {
            value: true,
            value_read_only: true,
            ..Default::default()
        };
        assert!(map_patterns(ro).is_empty());
        let all = Patterns {
            toggle: true,
            value: true,
            selection_item: true,
            expand_collapse: true,
            scroll_item: true,
            scroll: true,
            ..Default::default()
        };
        assert_eq!(
            map_patterns(all),
            vec![
                Press,
                SetValue,
                Select,
                Expand,
                Collapse,
                ScrollIntoView,
                Scroll
            ]
        );
    }

    #[test]
    fn press_preference() {
        let both = Patterns {
            invoke: true,
            toggle: true,
            ..Default::default()
        };
        assert_eq!(press_via(both), Some(PressVia::Invoke));
        let legacy = Patterns {
            legacy_default_action: true,
            ..Default::default()
        };
        assert_eq!(press_via(legacy), Some(PressVia::LegacyDefaultAction));
        assert_eq!(press_via(Patterns::default()), None);
    }

    #[test]
    fn states() {
        assert_eq!(toggle_checked(1), Some(true));
        assert_eq!(toggle_checked(2), None);
        assert_eq!(expanded_state(0), Some(false));
        assert_eq!(expanded_state(3), None);
    }
}
