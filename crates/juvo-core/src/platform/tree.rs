use serde::{Deserialize, Serialize};

use super::{AppId, PlatformResult, Rect, ScrollDirection, WindowId};

/// Opaque platform token for one UI element (an AXUIElement or a UIA
/// element behind the scenes). Valid until the element goes away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ElementHandle(pub u64);

/// Platform-neutral element roles. Each OS implementation maps its own roles here.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Window,
    Button,
    CheckBox,
    RadioButton,
    Switch,
    TextField,
    /// Password or other secure input. Its value is never read.
    SecureField,
    TextArea,
    Link,
    MenuBar,
    Menu,
    MenuItem,
    ComboBox,
    List,
    ListItem,
    Table,
    Row,
    Cell,
    TabList,
    Tab,
    Slider,
    ScrollArea,
    Toolbar,
    Image,
    StaticText,
    Group,
    /// A role with no neutral mapping; holds the raw platform role name.
    Other(String),
}

impl Role {
    /// Short name used in numbered element listings, e.g. `button`.
    pub fn label(&self) -> &str {
        match self {
            Role::Window => "window",
            Role::Button => "button",
            Role::CheckBox => "checkbox",
            Role::RadioButton => "radio",
            Role::Switch => "switch",
            Role::TextField => "textfield",
            Role::SecureField => "secure_field",
            Role::TextArea => "textarea",
            Role::Link => "link",
            Role::MenuBar => "menubar",
            Role::Menu => "menu",
            Role::MenuItem => "menuitem",
            Role::ComboBox => "combobox",
            Role::List => "list",
            Role::ListItem => "listitem",
            Role::Table => "table",
            Role::Row => "row",
            Role::Cell => "cell",
            Role::TabList => "tablist",
            Role::Tab => "tab",
            Role::Slider => "slider",
            Role::ScrollArea => "scrollarea",
            Role::Toolbar => "toolbar",
            Role::Image => "image",
            Role::StaticText => "text",
            Role::Group => "group",
            Role::Other(raw) => raw,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ElementStates {
    pub enabled: bool,
    pub focused: bool,
    pub visible: bool,
    pub selected: bool,
    /// Secure input (password). Implementations must set this and leave `value` empty.
    pub secure: bool,
    /// `None` when the element cannot expand.
    pub expanded: Option<bool>,
    /// `None` when the element cannot be checked.
    pub checked: Option<bool>,
}

/// What can be done to an element, without arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ElementActionKind {
    Press,
    Focus,
    SetValue,
    Select,
    Expand,
    Collapse,
    ScrollIntoView,
    Scroll,
}

/// An action to perform on an element through the accessibility API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElementAction {
    Press,
    Focus,
    /// Text to put in the element. Never log it.
    SetValue(String),
    Select,
    Expand,
    Collapse,
    ScrollIntoView,
    Scroll {
        direction: ScrollDirection,
        amount: u32,
    },
}

impl ElementAction {
    pub fn kind(&self) -> ElementActionKind {
        match self {
            ElementAction::Press => ElementActionKind::Press,
            ElementAction::Focus => ElementActionKind::Focus,
            ElementAction::SetValue(_) => ElementActionKind::SetValue,
            ElementAction::Select => ElementActionKind::Select,
            ElementAction::Expand => ElementActionKind::Expand,
            ElementAction::Collapse => ElementActionKind::Collapse,
            ElementAction::ScrollIntoView => ElementActionKind::ScrollIntoView,
            ElementAction::Scroll { .. } => ElementActionKind::Scroll,
        }
    }
}

/// One node of an accessibility tree snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiNode {
    pub handle: ElementHandle,
    pub role: Role,
    /// Accessible name/label. May contain user content: never log it.
    pub name: String,
    /// Current value. Always `None` for secure fields.
    pub value: Option<String>,
    pub bounds: Option<Rect>,
    pub states: ElementStates,
    pub actions: Vec<ElementActionKind>,
    pub children: Vec<UiNode>,
}

impl UiNode {
    /// Depth-first, pre-order walk over this node and all descendants.
    pub fn walk(&self) -> impl Iterator<Item = &UiNode> {
        let mut stack = vec![self];
        std::iter::from_fn(move || {
            let node = stack.pop()?;
            stack.extend(node.children.iter().rev());
            Some(node)
        })
    }

    pub fn supports(&self, kind: ElementActionKind) -> bool {
        self.actions.contains(&kind)
    }
}

/// Which part of the UI to snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TreeScope {
    FocusedWindow,
    Window(WindowId),
    /// All windows of one app (Private Window mode).
    App(AppId),
}

/// Reading UI structure through AXUIElement / UI Automation.
pub trait AccessibilityTree: Send + Sync {
    /// Snapshot of the tree in scope. The root is a `Role::Window` node, or a
    /// `Role::Group` holding several windows for `TreeScope::App`.
    fn snapshot(&self, scope: &TreeScope) -> PlatformResult<UiNode>;

    /// Re-reads one element from the latest snapshot, cheaply, so callers can
    /// check it is still the same thing just before acting on it.
    fn describe(&self, element: ElementHandle) -> PlatformResult<ElementSummary>;
}

/// The live state of one element, as read just now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ElementSummary {
    pub name: String,
    pub bounds: Option<Rect>,
    pub enabled: bool,
}

/// Acting on elements through accessibility APIs, without moving the pointer.
pub trait ElementActions: Send + Sync {
    fn perform(&self, element: ElementHandle, action: &ElementAction) -> PlatformResult<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: u64, children: Vec<UiNode>) -> UiNode {
        UiNode {
            handle: ElementHandle(id),
            role: Role::Group,
            name: String::new(),
            value: None,
            bounds: None,
            states: ElementStates::default(),
            actions: vec![],
            children,
        }
    }

    #[test]
    fn walk_is_preorder() {
        let tree = node(1, vec![node(2, vec![node(3, vec![])]), node(4, vec![])]);
        let ids: Vec<u64> = tree.walk().map(|n| n.handle.0).collect();
        assert_eq!(ids, vec![1, 2, 3, 4]);
    }

    #[test]
    fn action_kind_matches_variant() {
        assert_eq!(
            ElementAction::SetValue("x".into()).kind(),
            ElementActionKind::SetValue
        );
        let scroll = ElementAction::Scroll {
            direction: ScrollDirection::Down,
            amount: 3,
        };
        assert_eq!(scroll.kind(), ElementActionKind::Scroll);
    }

    #[test]
    fn role_labels() {
        assert_eq!(Role::SecureField.label(), "secure_field");
        assert_eq!(Role::Other("AXSplitter".into()).label(), "AXSplitter");
    }

    #[test]
    fn supports_checks_actions() {
        let mut n = node(1, vec![]);
        n.actions = vec![ElementActionKind::Press];
        assert!(n.supports(ElementActionKind::Press));
        assert!(!n.supports(ElementActionKind::SetValue));
    }
}
