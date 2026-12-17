//! Accessibility tree and element actions through AXUIElement.
//!
//! Snapshots are bounded (node count, depth, time) and every AX call has a
//! short messaging timeout, so a slow or huge app cannot stall Juvo.
//! Element handles are valid for one snapshot: taking a new snapshot
//! replaces them, and old handles report `ElementGone`.

use std::collections::HashMap;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use objc2_app_kit::NSRunningApplication;
use objc2_application_services::{AXError, AXIsProcessTrusted, AXUIElement, AXValue, AXValueType};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFNumber, CFRetained, CFString, CFType, CGPoint, CGSize,
};
use objc2_foundation::NSString;

use super::ax_map::{
    cap_text, map_actions, map_role, may_read_value, pick_name, refine_with_parent, settable_query,
    value_is_checked_state, Settable,
};
use super::SendBox;
use crate::platform::{
    AccessibilityTree, ElementAction, ElementActions, ElementHandle, ElementStates, ElementSummary,
    Permission, PlatformError, PlatformResult, Rect, Role, TreeScope, UiNode,
};

const MAX_NODES: usize = 4000;
const MAX_DEPTH: usize = 48;
const BUDGET: Duration = Duration::from_millis(1500);
/// Seconds an individual AX call may block before giving up.
const MESSAGING_TIMEOUT: f32 = 0.25;
const MAX_TEXT_CHARS: usize = 400;

type Element = CFRetained<AXUIElement>;

/// AXUIElement-backed [`AccessibilityTree`] and [`ElementActions`].
#[derive(Default)]
pub struct MacAccessibility {
    elements: Mutex<HashMap<u64, SendBox<Element>>>,
}

static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);

impl MacAccessibility {
    pub fn new() -> Self {
        Self::default()
    }
}

fn ensure_trusted() -> PlatformResult<()> {
    // SAFETY: no arguments; reads process trust state.
    if unsafe { AXIsProcessTrusted() } {
        Ok(())
    } else {
        Err(PlatformError::PermissionDenied(Permission::Accessibility))
    }
}

fn ax_err(e: AXError) -> PlatformError {
    match e.0 {
        -25202 | -25201 => PlatformError::ElementGone, // invalid element / illegal argument
        -25204 => PlatformError::Timeout,              // cannot complete
        -25211 => PlatformError::PermissionDenied(Permission::Accessibility), // API disabled
        -25205 | -25206 => PlatformError::ActionUnsupported("ax"), // action/attribute unsupported
        code => PlatformError::Os(format!("AX error {code}")),
    }
}

fn copy_attr(el: &AXUIElement, name: &str) -> Option<CFRetained<CFType>> {
    let attr = CFString::from_str(name);
    let mut out: *const CFType = std::ptr::null();
    // SAFETY: valid element/attribute; `out` receives a +1 reference or stays null.
    let err = unsafe { el.copy_attribute_value(&attr, NonNull::from(&mut out)) };
    if err != AXError::Success {
        return None;
    }
    // SAFETY: non-null `out` is an owned (+1) CFType.
    NonNull::new(out as *mut CFType).map(|p| unsafe { CFRetained::from_raw(p) })
}

fn string_attr(el: &AXUIElement, name: &str) -> Option<String> {
    let v = copy_attr(el, name)?;
    v.downcast_ref::<CFString>().map(|s| s.to_string())
}

fn bool_attr(el: &AXUIElement, name: &str) -> Option<bool> {
    let v = copy_attr(el, name)?;
    v.downcast_ref::<CFBoolean>().map(|b| b.as_bool())
}

fn element_attr(el: &AXUIElement, name: &str) -> Option<Element> {
    copy_attr(el, name)?.downcast::<AXUIElement>().ok()
}

fn children(el: &AXUIElement) -> Vec<Element> {
    let Some(v) = copy_attr(el, "AXChildren") else {
        return Vec::new();
    };
    let Ok(arr) = v.downcast::<CFArray>() else {
        return Vec::new();
    };
    // SAFETY: AXChildren is documented as an array of AXUIElements.
    let arr: CFRetained<CFArray<AXUIElement>> = unsafe { CFRetained::cast_unchecked(arr) };
    arr.iter().collect()
}

fn ax_value<T: Default>(el: &AXUIElement, name: &str, ty: AXValueType) -> Option<T> {
    let v = copy_attr(el, name)?;
    let v = v.downcast_ref::<AXValue>()?;
    let mut out = T::default();
    // SAFETY: `out` matches `ty` (CGPoint/CGSize) and is valid for writes.
    let ok = unsafe { v.value(ty, NonNull::from(&mut out).cast()) };
    ok.then_some(out)
}

fn bounds(el: &AXUIElement) -> Option<Rect> {
    let p: CGPoint = ax_value(el, "AXPosition", AXValueType::CGPoint)?;
    let s: CGSize = ax_value(el, "AXSize", AXValueType::CGSize)?;
    Some(Rect::new(p.x, p.y, s.width, s.height))
}

fn settable(el: &AXUIElement, name: &str) -> bool {
    let attr = CFString::from_str(name);
    let mut out: u8 = 0;
    // SAFETY: valid element/attribute and out-pointer.
    let err = unsafe { el.is_attribute_settable(&attr, NonNull::from(&mut out)) };
    err == AXError::Success && out != 0
}

fn action_names(el: &AXUIElement) -> Vec<String> {
    let mut out: *const CFArray = std::ptr::null();
    // SAFETY: valid element; `out` receives a +1 array or stays null.
    let err = unsafe { el.copy_action_names(NonNull::from(&mut out)) };
    if err != AXError::Success {
        return Vec::new();
    }
    let Some(p) = NonNull::new(out as *mut CFArray) else {
        return Vec::new();
    };
    // SAFETY: owned array of CFStrings per the AX API.
    let arr: CFRetained<CFArray<CFString>> =
        unsafe { CFRetained::cast_unchecked(CFRetained::from_raw(p)) };
    arr.iter().map(|s| s.to_string()).collect()
}

fn checked_value(el: &AXUIElement) -> Option<bool> {
    let v = copy_attr(el, "AXValue")?;
    if let Some(b) = v.downcast_ref::<CFBoolean>() {
        return Some(b.as_bool());
    }
    v.downcast_ref::<CFNumber>()
        .and_then(|n| n.as_i64())
        .map(|n| n != 0)
}

fn text_value(el: &AXUIElement) -> Option<String> {
    let v = copy_attr(el, "AXValue")?;
    if let Some(s) = v.downcast_ref::<CFString>() {
        return Some(cap_text(s.to_string(), MAX_TEXT_CHARS));
    }
    v.downcast_ref::<CFNumber>()
        .and_then(|n| n.as_f64())
        .map(|n| n.to_string())
}

struct Walk {
    started: Instant,
    count: usize,
    registry: HashMap<u64, SendBox<Element>>,
}

impl Walk {
    fn exhausted(&self) -> bool {
        self.count >= MAX_NODES || self.started.elapsed() > BUDGET
    }

    fn node(
        &mut self,
        el: Element,
        depth: usize,
        parent: Option<&Role>,
        inside_secure: bool,
    ) -> UiNode {
        self.count += 1;
        // SAFETY: valid element; failure just means calls may block longer.
        let _ = unsafe { el.set_messaging_timeout(MESSAGING_TIMEOUT) };
        let raw_role = string_attr(&el, "AXRole").unwrap_or_default();
        let subrole = string_attr(&el, "AXSubrole");
        let role = refine_with_parent(map_role(&raw_role, subrole.as_deref()), parent);
        let secure = role == Role::SecureField;
        let mut name = pick_name(
            string_attr(&el, "AXTitle"),
            string_attr(&el, "AXDescription"),
            string_attr(&el, "AXPlaceholderValue"),
        );
        let mut states = ElementStates {
            enabled: bool_attr(&el, "AXEnabled").unwrap_or(true),
            focused: bool_attr(&el, "AXFocused").unwrap_or(false),
            selected: bool_attr(&el, "AXSelected").unwrap_or(false),
            expanded: bool_attr(&el, "AXExpanded"),
            secure,
            ..Default::default()
        };
        let mut value = None;
        if may_read_value(&role, secure, inside_secure) {
            if value_is_checked_state(&role) {
                states.checked = checked_value(&el);
            } else {
                value = text_value(&el);
                if role == Role::StaticText && name.is_empty() {
                    name = value.take().unwrap_or_default();
                }
            }
        }
        let bounds = bounds(&el);
        states.visible = bounds.is_some_and(|b| !b.is_empty());
        let q = settable_query(&role);
        let s = Settable {
            value: q.value && settable(&el, "AXValue"),
            focused: q.focused && settable(&el, "AXFocused"),
            selected: q.selected && settable(&el, "AXSelected"),
            expanded: q.expanded && settable(&el, "AXExpanded"),
        };
        let names = action_names(&el);
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let actions = map_actions(&names, s);

        let kids = if depth < MAX_DEPTH {
            children(&el)
        } else {
            Vec::new()
        };
        let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
        self.registry.insert(handle, SendBox(el));
        let mut child_nodes = Vec::new();
        for k in kids {
            if self.exhausted() {
                break;
            }
            child_nodes.push(self.node(k, depth + 1, Some(&role), inside_secure || secure));
        }
        UiNode {
            handle: ElementHandle(handle),
            role,
            name: cap_text(name, MAX_TEXT_CHARS),
            value,
            bounds,
            states,
            actions,
            children: child_nodes,
        }
    }
}

fn focused_window() -> PlatformResult<Element> {
    // SAFETY: creating the system-wide element has no preconditions.
    let system = unsafe { AXUIElement::new_system_wide() };
    let app = element_attr(&system, "AXFocusedApplication")
        .ok_or_else(|| PlatformError::NotFound("focused app".into()))?;
    element_attr(&app, "AXFocusedWindow")
        .or_else(|| element_attr(&app, "AXMainWindow"))
        .ok_or_else(|| PlatformError::NotFound("focused window".into()))
}

fn app_element(bundle_id: &str) -> PlatformResult<Element> {
    let id = NSString::from_str(bundle_id);
    let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(&id);
    let app = apps
        .iter()
        .next()
        .ok_or_else(|| PlatformError::NotFound("app not running".into()))?;
    let pid = app.processIdentifier();
    // SAFETY: AXUIElementCreateApplication accepts any pid.
    Ok(unsafe { AXUIElement::new_application(pid) })
}

impl AccessibilityTree for MacAccessibility {
    fn describe(&self, element: ElementHandle) -> PlatformResult<ElementSummary> {
        ensure_trusted()?;
        let el = {
            let map = self.elements.lock().unwrap_or_else(|e| e.into_inner());
            map.get(&element.0)
                .map(|b| b.0.clone())
                .ok_or(PlatformError::ElementGone)?
        };
        // A role read failing means the element is gone.
        string_attr(&el, "AXRole").ok_or(PlatformError::ElementGone)?;
        Ok(ElementSummary {
            name: cap_text(
                pick_name(
                    string_attr(&el, "AXTitle"),
                    string_attr(&el, "AXDescription"),
                    string_attr(&el, "AXPlaceholderValue"),
                ),
                MAX_TEXT_CHARS,
            ),
            bounds: bounds(&el),
            enabled: bool_attr(&el, "AXEnabled").unwrap_or(true),
        })
    }

    fn snapshot(&self, scope: &TreeScope) -> PlatformResult<UiNode> {
        ensure_trusted()?;
        let mut walk = Walk {
            started: Instant::now(),
            count: 0,
            registry: HashMap::new(),
        };
        let root = match scope {
            TreeScope::FocusedWindow => walk.node(focused_window()?, 0, None, false),
            TreeScope::App(app) => {
                let app_el = app_element(&app.0)?;
                let windows = copy_attr(&app_el, "AXWindows")
                    .and_then(|v| v.downcast::<CFArray>().ok())
                    // SAFETY: AXWindows is an array of AXUIElements.
                    .map(|a| unsafe { CFRetained::cast_unchecked::<CFArray<AXUIElement>>(a) })
                    .map(|a| a.iter().collect::<Vec<_>>())
                    .unwrap_or_default();
                let children = windows
                    .into_iter()
                    .map(|w| walk.node(w, 1, Some(&Role::Group), false))
                    .collect();
                UiNode {
                    handle: ElementHandle(0),
                    role: Role::Group,
                    name: String::new(),
                    value: None,
                    bounds: None,
                    states: ElementStates::default(),
                    actions: vec![],
                    children,
                }
            }
            TreeScope::Window(_) => {
                return Err(PlatformError::Unsupported(
                    "window scope on macOS; use App scope",
                ))
            }
        };
        *self.elements.lock().unwrap_or_else(|e| e.into_inner()) = walk.registry;
        Ok(root)
    }
}

fn set(el: &AXUIElement, name: &str, value: &CFType) -> PlatformResult<()> {
    let attr = CFString::from_str(name);
    // SAFETY: valid element, attribute and CF value.
    let err = unsafe { el.set_attribute_value(&attr, value) };
    if err == AXError::Success {
        Ok(())
    } else {
        Err(ax_err(err))
    }
}

fn perform_named(el: &AXUIElement, action: &str) -> PlatformResult<()> {
    let name = CFString::from_str(action);
    // SAFETY: valid element and action name.
    let err = unsafe { el.perform_action(&name) };
    if err == AXError::Success {
        Ok(())
    } else {
        Err(ax_err(err))
    }
}

impl ElementActions for MacAccessibility {
    fn perform(&self, element: ElementHandle, action: &ElementAction) -> PlatformResult<()> {
        ensure_trusted()?;
        let el = {
            let map = self.elements.lock().unwrap_or_else(|e| e.into_inner());
            map.get(&element.0)
                .map(|b| b.0.clone())
                .ok_or(PlatformError::ElementGone)?
        };
        let yes: &CFType = CFBoolean::new(true);
        let no: &CFType = CFBoolean::new(false);
        match action {
            ElementAction::Press => perform_named(&el, "AXPress"),
            ElementAction::Focus => set(&el, "AXFocused", yes),
            ElementAction::SetValue(text) => set(&el, "AXValue", &CFString::from_str(text)),
            ElementAction::Select => set(&el, "AXSelected", yes),
            ElementAction::Expand => {
                set(&el, "AXExpanded", yes).or_else(|_| perform_named(&el, "AXShowMenu"))
            }
            ElementAction::Collapse => {
                set(&el, "AXExpanded", no).or_else(|_| perform_named(&el, "AXCancel"))
            }
            ElementAction::ScrollIntoView => perform_named(&el, "AXScrollToVisible"),
            ElementAction::Scroll { .. } => Err(PlatformError::ActionUnsupported("scroll")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_mapping() {
        assert_eq!(ax_err(AXError(-25202)), PlatformError::ElementGone);
        assert_eq!(ax_err(AXError(-25204)), PlatformError::Timeout);
        assert!(matches!(ax_err(AXError(-1)), PlatformError::Os(_)));
    }

    #[test]
    fn stale_handles_are_gone() {
        let ax = MacAccessibility::new();
        // Without Accessibility permission this is PermissionDenied; with it, ElementGone.
        let r = ax.perform(ElementHandle(u64::MAX), &ElementAction::Press);
        assert!(matches!(
            r,
            Err(PlatformError::ElementGone | PlatformError::PermissionDenied(_))
        ));
    }

    /// Reads the focused window's tree. Needs Accessibility permission. Run manually:
    /// `cargo test -p juvo-core mac_ax_smoke -- --ignored --nocapture`
    #[test]
    #[ignore = "reads the real accessibility tree; run manually"]
    fn mac_ax_smoke() {
        let ax = MacAccessibility::new();
        let start = Instant::now();
        let tree = ax.snapshot(&TreeScope::FocusedWindow).unwrap();
        let n = tree.walk().count();
        assert_eq!(tree.role, Role::Window);
        assert!(tree
            .walk()
            .filter(|n| n.role == Role::SecureField)
            .all(|n| n.value.is_none()));
        // Counts and timing only: never names or values.
        eprintln!("{n} nodes in {:?}", start.elapsed());
    }
}
