//! Building blocks for the scripted apps the benchmark tasks run on.
//! Everything is invented for Juvo; nothing touches the real screen.

use juvo_core::platform::fake::{el, window, FakePlatform, FakeScreen, Trigger, UiNodeExt};
use juvo_core::platform::{ElementActionKind as K, ElementHandle, Rect, Role, UiNode};

const ROW: f64 = 32.0;
const WIDTH: f64 = 640.0;

pub fn button(handle: u64, name: &str) -> UiNode {
    el(handle, Role::Button, name).can(&[K::Press])
}

pub fn field(handle: u64, name: &str) -> UiNode {
    el(handle, Role::TextField, name).can(&[K::Focus, K::SetValue])
}

pub fn area(handle: u64, name: &str) -> UiNode {
    el(handle, Role::TextArea, name).can(&[K::Focus, K::SetValue])
}

pub fn text(handle: u64, words: &str) -> UiNode {
    el(handle, Role::StaticText, words)
}

pub fn checkbox(handle: u64, name: &str, checked: bool) -> UiNode {
    let mut n = el(handle, Role::CheckBox, name).can(&[K::Press]);
    n.states.checked = Some(checked);
    n
}

pub fn menu_item(handle: u64, name: &str) -> UiNode {
    el(handle, Role::MenuItem, name).can(&[K::Press])
}

pub fn group(handle: u64, role: Role, name: &str, children: Vec<UiNode>) -> UiNode {
    el(handle, role, name).children(children)
}

/// Gives every node bounds: one line each, rows laid out left to right.
fn lay_out(n: &mut UiNode, x: f64, y: &mut f64, width: f64) {
    if n.children.is_empty() {
        n.bounds = Some(Rect::new(x, *y, width, ROW - 8.0));
        *y += ROW;
        return;
    }
    let top = *y;
    if n.role == Role::Row {
        let each = width / n.children.len() as f64;
        for (i, c) in n.children.iter_mut().enumerate() {
            let mut row_y = top;
            lay_out(c, x + each * i as f64, &mut row_y, each - 8.0);
        }
        *y = top + ROW;
    } else {
        for c in &mut n.children {
            lay_out(c, x + 8.0, y, width - 16.0);
        }
    }
    n.bounds = Some(Rect::new(x, top, width, *y - top));
}

/// One state of an app's window.
pub fn page(app: &str, title: &str, children: Vec<UiNode>) -> FakeScreen {
    let mut root = el(1, Role::Window, title).children(children);
    let mut y = 40.0;
    lay_out(&mut root, 80.0, &mut y, WIDTH);
    FakeScreen {
        windows: vec![window(1, app, title, Rect::new(80.0, 40.0, WIDTH, y))],
        tree: root,
        fill: [240, 240, 240, 255],
    }
}

/// Pressing `handle` on screen `from` leads to screen `to`.
pub fn press(p: &FakePlatform, from: &str, handle: u64, to: &str) {
    p.on(
        from,
        Trigger::Element {
            element: ElementHandle(handle),
            kind: K::Press,
        },
        to,
    );
}
