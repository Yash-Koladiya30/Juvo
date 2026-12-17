//! Numbered elements: the accessibility tree flattened into a short,
//! ordered list the planner can refer to by number (`[12] button "Send"`).
//!
//! IDs are valid for one snapshot only. Secure field values never appear:
//! the platform layer already strips them, and rendering checks again.

use crate::platform::{
    ElementAction, ElementActionKind, ElementHandle, ElementStates, Point, Rect, Role, UiNode,
};

const MAX_NAME_CHARS: usize = 80;
const MAX_VALUE_CHARS: usize = 120;
/// Elements whose tops are within this many units count as one row.
const ROW_TOLERANCE: f64 = 8.0;

#[derive(Debug, Clone, PartialEq)]
pub struct NumberedElement {
    /// 1-based, valid for this snapshot only.
    pub id: u32,
    pub handle: ElementHandle,
    pub role: Role,
    pub name: String,
    /// Never set for secure fields.
    pub value: Option<String>,
    pub bounds: Rect,
    pub states: ElementStates,
    pub actions: Vec<ElementActionKind>,
    /// Name of the nearest named container (dialog, list, toolbar…), to tell
    /// identical controls apart.
    pub context: Option<String>,
}

impl NumberedElement {
    /// The accessibility action that does what a click would, if there is
    /// one: press it, pick it, open it, or put the cursor in it.
    pub fn click_action(&self) -> Option<ElementAction> {
        use ElementActionKind as K;
        let can = |k| self.actions.contains(&k);
        let takes_text = matches!(
            self.role,
            Role::TextField | Role::TextArea | Role::SecureField
        );
        if can(K::Press) {
            Some(ElementAction::Press)
        } else if can(K::Select) {
            Some(ElementAction::Select)
        } else if self.role == Role::ComboBox && can(K::Expand) {
            Some(ElementAction::Expand)
        } else if takes_text && can(K::Focus) {
            Some(ElementAction::Focus)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ListOptions {
    /// Only elements intersecting this area are listed (screen or window bounds).
    pub viewport: Option<Rect>,
    pub max_elements: usize,
}

impl Default for ListOptions {
    fn default() -> Self {
        Self {
            viewport: None,
            max_elements: 200,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ElementList {
    pub elements: Vec<NumberedElement>,
    /// How many qualifying elements were left out by the cap.
    pub truncated: usize,
}

fn is_container(role: &Role) -> bool {
    matches!(
        role,
        Role::Window
            | Role::Group
            | Role::List
            | Role::Table
            | Role::Row
            | Role::TabList
            | Role::ScrollArea
            | Role::Toolbar
            | Role::Menu
            | Role::MenuBar
    )
}

/// Worth listing: something you can act on, or text that carries meaning.
fn qualifies(n: &UiNode) -> bool {
    if !n.actions.is_empty() {
        return true;
    }
    match n.role {
        Role::StaticText | Role::Image => !n.name.trim().is_empty(),
        Role::TextField | Role::TextArea | Role::SecureField | Role::ComboBox => true,
        _ => !is_container(&n.role) && !n.name.trim().is_empty(),
    }
}

/// Lower is listed first: open menus, then dialogs/sheets, then the rest.
fn band(in_menu: bool, in_dialog: bool) -> u8 {
    if in_menu {
        0
    } else if in_dialog {
        1
    } else {
        2
    }
}

struct Candidate {
    band: u8,
    node_index: usize,
    el: NumberedElement,
}

impl ElementList {
    pub fn from_tree(tree: &UiNode, opts: &ListOptions) -> Self {
        let mut cands = Vec::new();
        let mut index = 0usize;
        collect(
            tree, opts, None, None, false, false, true, &mut index, &mut cands,
        );
        // Reading order within each band: rows top to bottom, then left to right.
        cands.sort_by(|a, b| {
            a.band.cmp(&b.band).then_with(|| {
                let (ra, rb) = (a.el.bounds, b.el.bounds);
                if (ra.y - rb.y).abs() <= ROW_TOLERANCE {
                    ra.x.total_cmp(&rb.x).then(a.node_index.cmp(&b.node_index))
                } else {
                    ra.y.total_cmp(&rb.y)
                }
            })
        });
        let truncated = cands.len().saturating_sub(opts.max_elements);
        let elements = cands
            .into_iter()
            .take(opts.max_elements)
            .enumerate()
            .map(|(i, mut c)| {
                c.el.id = i as u32 + 1;
                c.el
            })
            .collect();
        Self {
            elements,
            truncated,
        }
    }

    pub fn get(&self, id: u32) -> Option<&NumberedElement> {
        id.checked_sub(1)
            .and_then(|i| self.elements.get(i as usize))
    }

    pub fn by_handle(&self, handle: ElementHandle) -> Option<&NumberedElement> {
        self.elements.iter().find(|e| e.handle == handle)
    }

    /// The smallest listed element containing `p`.
    pub fn at_point(&self, p: Point) -> Option<&NumberedElement> {
        self.elements
            .iter()
            .filter(|e| e.bounds.contains(p))
            .min_by(|a, b| {
                (a.bounds.width * a.bounds.height).total_cmp(&(b.bounds.width * b.bounds.height))
            })
    }

    /// Compact text for the planner, one element per line.
    pub fn render(&self) -> String {
        let mut out = String::new();
        for e in &self.elements {
            out.push_str(&render_line(e));
            out.push('\n');
        }
        if self.truncated > 0 {
            out.push_str(&format!("(+{} more not listed)\n", self.truncated));
        }
        out
    }
}

#[allow(clippy::too_many_arguments)]
fn collect(
    n: &UiNode,
    opts: &ListOptions,
    context: Option<&str>,
    parent_name: Option<&str>,
    in_menu: bool,
    in_dialog: bool,
    is_root: bool,
    index: &mut usize,
    out: &mut Vec<Candidate>,
) {
    *index += 1;
    let my_index = *index;
    let visible = n.states.visible
        && n.bounds.is_some_and(|b| !b.is_empty())
        && match (opts.viewport, n.bounds) {
            (Some(v), Some(b)) => v.intersection(&b).is_some(),
            _ => true,
        };
    // A label that only repeats its actionable parent's name adds nothing.
    let duplicate_label =
        n.role == Role::StaticText && parent_name.is_some_and(|p| p.trim() == n.name.trim());
    if visible && qualifies(n) && !duplicate_label && !is_root {
        let secure = n.states.secure || n.role == Role::SecureField;
        out.push(Candidate {
            band: band(in_menu, in_dialog),
            node_index: my_index,
            el: NumberedElement {
                id: 0,
                handle: n.handle,
                role: n.role.clone(),
                name: n.name.clone(),
                value: if secure { None } else { n.value.clone() },
                bounds: n.bounds.unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0)),
                states: n.states,
                actions: n.actions.clone(),
                context: context.map(str::to_owned),
            },
        });
    }
    // Hidden subtrees (collapsed menus, offscreen panes) are skipped entirely,
    // except the root, whose own visibility may be unknown.
    if !visible && !is_root && n.bounds.is_some() {
        return;
    }
    let named_container = is_container(&n.role) && !n.name.trim().is_empty() && !is_root;
    let next_context = if named_container {
        Some(n.name.as_str())
    } else {
        context
    };
    let next_menu = in_menu || n.role == Role::Menu;
    let next_dialog = in_dialog || (n.role == Role::Window && !is_root);
    let actionable_name = (!n.actions.is_empty()).then_some(n.name.as_str());
    for c in &n.children {
        collect(
            c,
            opts,
            next_context,
            actionable_name,
            next_menu,
            next_dialog,
            false,
            index,
            out,
        );
    }
}

fn clip(s: &str, max: usize) -> String {
    let flat: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let flat = flat.trim();
    match flat.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &flat[..i]),
        None => flat.to_owned(),
    }
}

fn quoted(s: &str, max: usize) -> String {
    format!(
        "\"{}\"",
        clip(s, max).replace('\\', "\\\\").replace('"', "\\\"")
    )
}

fn render_line(e: &NumberedElement) -> String {
    let mut line = format!("[{}] {}", e.id, e.role.label());
    if !e.name.trim().is_empty() {
        line.push(' ');
        line.push_str(&quoted(&e.name, MAX_NAME_CHARS));
    }
    let secure = e.states.secure || e.role == Role::SecureField;
    if let (Some(v), false) = (&e.value, secure) {
        line.push_str(" value=");
        line.push_str(&quoted(v, MAX_VALUE_CHARS));
    }
    let mut flags = Vec::new();
    if !e.states.enabled {
        flags.push("disabled");
    }
    if e.states.focused {
        flags.push("focused");
    }
    if e.states.selected {
        flags.push("selected");
    }
    match e.states.checked {
        Some(true) => flags.push("checked"),
        Some(false) => flags.push("unchecked"),
        None => {}
    }
    match e.states.expanded {
        Some(true) => flags.push("expanded"),
        Some(false) => flags.push("collapsed"),
        None => {}
    }
    if is_container(&e.role) && e.actions.contains(&ElementActionKind::Scroll) {
        flags.push("scrollable");
    }
    if !flags.is_empty() {
        line.push_str(&format!(" ({})", flags.join(", ")));
    }
    if let Some(c) = &e.context {
        line.push_str(" in ");
        line.push_str(&quoted(c, 40));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::fake::{el, UiNodeExt};
    use ElementActionKind::*;

    #[test]
    fn clicking_prefers_what_the_element_offers() {
        let action = |role: Role, can: &[ElementActionKind]| {
            let tree =
                el(1, Role::Window, "w").child(el(2, role, "x").at(0.0, 0.0, 10.0, 10.0).can(can));
            ElementList::from_tree(&tree, &ListOptions::default()).elements[0].click_action()
        };
        assert_eq!(
            action(Role::Button, &[Focus, Press]),
            Some(ElementAction::Press)
        );
        assert_eq!(
            action(Role::ListItem, &[Select]),
            Some(ElementAction::Select)
        );
        assert_eq!(
            action(Role::TextField, &[SetValue, Focus]),
            Some(ElementAction::Focus)
        );
        assert_eq!(
            action(Role::ComboBox, &[Expand]),
            Some(ElementAction::Expand)
        );
        // Focusing a button is not clicking it.
        assert_eq!(action(Role::Button, &[Focus]), None);
    }

    #[test]
    fn scrollable_containers_say_so() {
        let tree = el(1, Role::Window, "w").child(
            el(2, Role::List, "Songs")
                .at(0.0, 0.0, 10.0, 10.0)
                .can(&[Scroll]),
        );
        let list = ElementList::from_tree(&tree, &ListOptions::default());
        assert_eq!(list.render(), "[1] list \"Songs\" (scrollable)\n");
    }

    fn compose() -> UiNode {
        el(1, Role::Window, "Compose")
            .at(0.0, 0.0, 800.0, 600.0)
            .child(
                el(2, Role::Toolbar, "Formatting")
                    .at(0.0, 0.0, 800.0, 30.0)
                    .child(
                        el(3, Role::Button, "Bold")
                            .at(10.0, 5.0, 20.0, 20.0)
                            .can(&[Press]),
                    )
                    .child(
                        el(4, Role::Button, "Italic")
                            .at(40.0, 5.0, 20.0, 20.0)
                            .can(&[Press]),
                    ),
            )
            .child(
                el(5, Role::TextField, "To")
                    .at(10.0, 40.0, 300.0, 24.0)
                    .value("priya@example.com")
                    .can(&[SetValue]),
            )
            .child(
                el(6, Role::SecureField, "Password")
                    .at(10.0, 70.0, 300.0, 24.0)
                    .value("hunter2"),
            )
            .child(
                el(7, Role::Button, "Send")
                    .at(700.0, 40.0, 80.0, 24.0)
                    .can(&[Press])
                    .child(el(8, Role::StaticText, "Send").at(710.0, 44.0, 40.0, 16.0)),
            )
            .child(el(9, Role::Group, "").at(0.0, 100.0, 800.0, 400.0))
            .child(
                el(10, Role::Button, "Hidden")
                    .at(0.0, 0.0, 10.0, 10.0)
                    .can(&[Press])
                    .hidden(),
            )
            .child(
                el(11, Role::Button, "Disabled")
                    .at(10.0, 560.0, 80.0, 24.0)
                    .can(&[Press])
                    .disabled(),
            )
            .child(
                el(12, Role::Button, "Offscreen")
                    .at(2000.0, 10.0, 80.0, 24.0)
                    .can(&[Press]),
            )
    }

    fn list() -> ElementList {
        let opts = ListOptions {
            viewport: Some(Rect::new(0.0, 0.0, 1440.0, 900.0)),
            ..Default::default()
        };
        ElementList::from_tree(&compose(), &opts)
    }

    #[test]
    fn lists_visible_meaningful_elements_in_reading_order() {
        let l = list();
        let names: Vec<&str> = l.elements.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["Bold", "Italic", "To", "Send", "Password", "Disabled"]
        );
    }

    #[test]
    fn ids_are_sequential_and_resolvable() {
        let l = list();
        assert_eq!(l.get(1).unwrap().name, "Bold");
        assert_eq!(l.get(4).unwrap().handle, ElementHandle(7));
        assert!(l.get(0).is_none());
        assert!(l.get(99).is_none());
        assert_eq!(l.by_handle(ElementHandle(5)).unwrap().id, 3);
    }

    #[test]
    fn rendering_is_compact_and_never_shows_secrets() {
        let text = list().render();
        assert!(text.contains("[1] button \"Bold\" in \"Formatting\""));
        assert!(text.contains("[3] textfield \"To\" value=\"priya@example.com\""));
        assert!(text.contains("[5] secure_field \"Password\"\n"));
        assert!(text.contains("[6] button \"Disabled\" (disabled)"));
        assert!(!text.contains("hunter2"));
    }

    #[test]
    fn cap_reports_truncation() {
        let opts = ListOptions {
            viewport: None,
            max_elements: 2,
        };
        let l = ElementList::from_tree(&compose(), &opts);
        assert_eq!(l.elements.len(), 2);
        assert!(l.truncated >= 4);
        assert!(l.render().ends_with("more not listed)\n"));
    }

    #[test]
    fn menus_and_dialogs_come_first() {
        let tree = el(1, Role::Window, "Main")
            .at(0.0, 0.0, 800.0, 600.0)
            .child(
                el(2, Role::Button, "Top")
                    .at(0.0, 0.0, 50.0, 20.0)
                    .can(&[Press]),
            )
            .child(
                el(3, Role::Window, "Save changes?")
                    .at(200.0, 200.0, 300.0, 150.0)
                    .child(
                        el(4, Role::Button, "Don't Save")
                            .at(210.0, 300.0, 80.0, 24.0)
                            .can(&[Press]),
                    ),
            )
            .child(
                el(5, Role::Menu, "").at(0.0, 20.0, 150.0, 100.0).child(
                    el(6, Role::MenuItem, "Copy")
                        .at(0.0, 20.0, 150.0, 20.0)
                        .can(&[Press]),
                ),
            );
        let l = ElementList::from_tree(&tree, &ListOptions::default());
        let names: Vec<&str> = l.elements.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["Copy", "Don't Save", "Top"]);
        assert_eq!(l.elements[1].context.as_deref(), Some("Save changes?"));
    }

    #[test]
    fn hit_testing_picks_smallest() {
        let l = list();
        assert_eq!(l.at_point(Point::new(15.0, 10.0)).unwrap().name, "Bold");
        assert!(l.at_point(Point::new(500.0, 300.0)).is_none());
    }

    #[test]
    fn names_are_escaped_and_clipped() {
        let tree = el(1, Role::Window, "W").at(0.0, 0.0, 100.0, 100.0).child(
            el(
                2,
                Role::Button,
                &format!("Say \"hi\"\nnow {}", "x".repeat(200)),
            )
            .at(0.0, 0.0, 10.0, 10.0)
            .can(&[Press]),
        );
        let text = ElementList::from_tree(&tree, &ListOptions::default()).render();
        assert!(text.starts_with("[1] button \"Say \\\"hi\\\" now xxx"));
        assert!(text.contains('…'));
        assert_eq!(text.lines().count(), 1);
    }
}
