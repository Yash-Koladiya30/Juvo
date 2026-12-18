//! Accessibility tree and element actions through UI Automation.
//!
//! One cached, bulk read per snapshot (control view, whole subtree). The
//! cache request never includes values: values are read afterwards, one by
//! one, and never for password fields or anything inside one. Connection
//! and transaction timeouts keep a hung app from stalling Juvo.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ::windows::core::{Interface, BOOL, PWSTR};
use ::windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, MAX_PATH};
use ::windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use ::windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use ::windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use ::windows::Win32::System::Variant::VARIANT;
use ::windows::Win32::UI::Accessibility::*;
use ::windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible,
};

use super::SendBox;
use crate::platform::tree_rules::{cap_text, may_read_value};
use crate::platform::uia_map::{
    expanded_state, map_control_type, map_patterns, press_via, toggle_checked, Patterns, PressVia,
};
use crate::platform::{
    AccessibilityTree, AppId, ElementAction, ElementActions, ElementHandle, ElementStates,
    ElementSummary, PlatformError, PlatformResult, Rect, Role, ScrollDirection, TreeScope, UiNode,
    WindowId,
};

const MAX_NODES: usize = 4000;
const MAX_DEPTH: usize = 48;
const BUDGET: Duration = Duration::from_millis(1500);
const CONNECTION_TIMEOUT_MS: u32 = 1000;
const TRANSACTION_TIMEOUT_MS: u32 = 1500;
const MAX_TEXT_CHARS: usize = 400;

static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);

struct Entry {
    element: SendBox<IUIAutomationElement>,
    patterns: Patterns,
}

/// UI Automation-backed [`AccessibilityTree`] and [`ElementActions`].
#[derive(Default)]
pub struct WinAccessibility {
    elements: Mutex<HashMap<u64, Entry>>,
}

impl WinAccessibility {
    pub fn new() -> Self {
        Self::default()
    }
}

fn os(context: &'static str) -> impl Fn(::windows::core::Error) -> PlatformError {
    move |e| PlatformError::Os(format!("{context}: 0x{:08X}", e.code().0))
}

/// Makes sure COM is usable on this thread. An STA thread (e.g. the UI
/// thread) reports RPC_E_CHANGED_MODE, which is fine: COM is initialised.
fn com() {
    // SAFETY: may be called repeatedly; failures leave COM as it was.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

fn automation() -> PlatformResult<IUIAutomation> {
    com();
    // SAFETY: standard in-process COM activation.
    let a: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }
        .map_err(os("CUIAutomation8"))?;
    if let Ok(a2) = a.cast::<IUIAutomation2>() {
        // SAFETY: plain setters on a valid object.
        unsafe {
            let _ = a2.SetConnectionTimeout(CONNECTION_TIMEOUT_MS);
            let _ = a2.SetTransactionTimeout(TRANSACTION_TIMEOUT_MS);
        }
    }
    Ok(a)
}

const CACHED_PROPERTIES: [UIA_PROPERTY_ID; 19] = [
    UIA_ControlTypePropertyId,
    UIA_NamePropertyId,
    UIA_BoundingRectanglePropertyId,
    UIA_IsEnabledPropertyId,
    UIA_HasKeyboardFocusPropertyId,
    UIA_IsKeyboardFocusablePropertyId,
    UIA_IsOffscreenPropertyId,
    UIA_IsPasswordPropertyId,
    UIA_IsInvokePatternAvailablePropertyId,
    UIA_IsTogglePatternAvailablePropertyId,
    UIA_IsValuePatternAvailablePropertyId,
    UIA_ValueIsReadOnlyPropertyId,
    UIA_IsSelectionItemPatternAvailablePropertyId,
    UIA_IsExpandCollapsePatternAvailablePropertyId,
    UIA_IsScrollItemPatternAvailablePropertyId,
    UIA_IsScrollPatternAvailablePropertyId,
    UIA_IsLegacyIAccessiblePatternAvailablePropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_ExpandCollapseExpandCollapseStatePropertyId,
];

fn cache_request(a: &IUIAutomation) -> PlatformResult<IUIAutomationCacheRequest> {
    // SAFETY: building a cache request on a valid automation object.
    unsafe {
        let req = a.CreateCacheRequest().map_err(os("CreateCacheRequest"))?;
        for p in CACHED_PROPERTIES {
            req.AddProperty(p).map_err(os("AddProperty"))?;
        }
        req.AddProperty(UIA_SelectionItemIsSelectedPropertyId)
            .map_err(os("AddProperty"))?;
        req.SetTreeScope(TreeScope_Subtree)
            .map_err(os("SetTreeScope"))?;
        req.SetTreeFilter(&a.ControlViewCondition().map_err(os("ControlView"))?)
            .map_err(os("SetTreeFilter"))?;
        Ok(req)
    }
}

fn cached(el: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> Option<VARIANT> {
    // SAFETY: the property was added to the cache request.
    unsafe { el.GetCachedPropertyValue(id) }.ok()
}

fn cached_bool(el: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> bool {
    cached(el, id)
        .and_then(|v| bool::try_from(&v).ok())
        .unwrap_or(false)
}

fn cached_i32(el: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> Option<i32> {
    cached(el, id).and_then(|v| i32::try_from(&v).ok())
}

fn patterns(el: &IUIAutomationElement) -> Patterns {
    Patterns {
        invoke: cached_bool(el, UIA_IsInvokePatternAvailablePropertyId),
        toggle: cached_bool(el, UIA_IsTogglePatternAvailablePropertyId),
        value: cached_bool(el, UIA_IsValuePatternAvailablePropertyId),
        value_read_only: cached_bool(el, UIA_ValueIsReadOnlyPropertyId),
        selection_item: cached_bool(el, UIA_IsSelectionItemPatternAvailablePropertyId),
        expand_collapse: cached_bool(el, UIA_IsExpandCollapsePatternAvailablePropertyId),
        scroll_item: cached_bool(el, UIA_IsScrollItemPatternAvailablePropertyId),
        scroll: cached_bool(el, UIA_IsScrollPatternAvailablePropertyId),
        legacy_default_action: cached_bool(el, UIA_IsLegacyIAccessiblePatternAvailablePropertyId),
        keyboard_focusable: cached_bool(el, UIA_IsKeyboardFocusablePropertyId),
    }
}

fn current_value(el: &IUIAutomationElement) -> Option<String> {
    // SAFETY: pattern lookup and read on a live element; failures yield None.
    unsafe {
        let p: IUIAutomationValuePattern = el.GetCurrentPatternAs(UIA_ValuePatternId).ok()?;
        p.CurrentValue().ok().map(|b| String::from_utf16_lossy(&b))
    }
}

struct Walk {
    started: Instant,
    count: usize,
    registry: HashMap<u64, Entry>,
}

impl Walk {
    fn exhausted(&self) -> bool {
        self.count >= MAX_NODES || self.started.elapsed() > BUDGET
    }

    fn node(&mut self, el: IUIAutomationElement, depth: usize, inside_secure: bool) -> UiNode {
        self.count += 1;
        // SAFETY: cached getters on an element built with our cache request.
        let (control, name, rect, enabled, focused, offscreen, password) = unsafe {
            (
                el.CachedControlType().map(|c| c.0).unwrap_or(0),
                el.CachedName()
                    .map(|b| String::from_utf16_lossy(&b))
                    .unwrap_or_default(),
                el.CachedBoundingRectangle().ok(),
                el.CachedIsEnabled().map(|b| b.as_bool()).unwrap_or(true),
                el.CachedHasKeyboardFocus()
                    .map(|b| b.as_bool())
                    .unwrap_or(false),
                el.CachedIsOffscreen().map(|b| b.as_bool()).unwrap_or(false),
                el.CachedIsPassword().map(|b| b.as_bool()).unwrap_or(false),
            )
        };
        let role = map_control_type(control, password);
        let secure = role == Role::SecureField;
        let pats = patterns(&el);
        let bounds = rect.map(|r| {
            Rect::new(
                r.left as f64,
                r.top as f64,
                (r.right - r.left) as f64,
                (r.bottom - r.top) as f64,
            )
        });
        let mut states = ElementStates {
            enabled,
            focused,
            visible: !offscreen && bounds.is_some_and(|b| !b.is_empty()),
            selected: cached_bool(&el, UIA_SelectionItemIsSelectedPropertyId),
            secure,
            expanded: if pats.expand_collapse {
                cached_i32(&el, UIA_ExpandCollapseExpandCollapseStatePropertyId)
                    .and_then(expanded_state)
            } else {
                None
            },
            checked: if pats.toggle {
                cached_i32(&el, UIA_ToggleToggleStatePropertyId).and_then(toggle_checked)
            } else {
                None
            },
        };
        if matches!(role, Role::CheckBox | Role::RadioButton | Role::Switch)
            && states.checked.is_none()
        {
            states.checked = Some(states.selected);
        }
        let value = (pats.value && may_read_value(&role, secure, inside_secure))
            .then(|| current_value(&el))
            .flatten()
            .map(|v| cap_text(v, MAX_TEXT_CHARS));

        let mut children = Vec::new();
        if depth < MAX_DEPTH {
            // SAFETY: cached children of a subtree-cached element.
            if let Ok(arr) = unsafe { el.GetCachedChildren() } {
                let len = unsafe { arr.Length() }.unwrap_or(0);
                for i in 0..len {
                    if self.exhausted() {
                        break;
                    }
                    if let Ok(child) = unsafe { arr.GetElement(i) } {
                        children.push(self.node(child, depth + 1, inside_secure || secure));
                    }
                }
            }
        }
        let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
        self.registry.insert(
            handle,
            Entry {
                element: SendBox(el),
                patterns: pats,
            },
        );
        UiNode {
            handle: ElementHandle(handle),
            role,
            name: cap_text(name, MAX_TEXT_CHARS),
            value,
            bounds,
            states,
            actions: map_patterns(pats),
            children,
        }
    }
}

pub(super) fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    // SAFETY: valid out-buffer of the documented size.
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    }
    .is_ok()
        && cloaked != 0
}

pub(super) fn process_path(pid: u32) -> Option<String> {
    // SAFETY: limited-information handle, closed below.
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; MAX_PATH as usize * 4];
    let mut len = buf.len() as u32;
    // SAFETY: buffer and length describe the same memory.
    let ok = unsafe {
        QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
    }
    .is_ok();
    // SAFETY: handle from OpenProcess.
    let _ = unsafe { CloseHandle(h) };
    ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
}

/// `AppId` on Windows is the executable path; a bare file name also matches.
fn app_matches(path: &str, app: &AppId) -> bool {
    let p = path.to_ascii_lowercase();
    let want = app.0.to_ascii_lowercase();
    p == want || p.rsplit(['\\', '/']).next() == Some(want.as_str())
}

fn app_windows(app: &AppId) -> Vec<HWND> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `&mut Vec<HWND>` passed below.
        let list = unsafe { &mut *(data.0 as *mut Vec<HWND>) };
        list.push(hwnd);
        BOOL(1)
    }
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: callback only pushes into `all`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize)) };
    all.into_iter()
        .filter(|&h| unsafe { IsWindowVisible(h) }.as_bool() && !is_cloaked(h))
        .filter(|&h| {
            let mut pid = 0u32;
            // SAFETY: valid window handle and out-pointer.
            unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
            process_path(pid).is_some_and(|p| app_matches(&p, app))
        })
        .collect()
}

fn hwnd(id: WindowId) -> HWND {
    HWND(id.0 as usize as *mut _)
}

impl AccessibilityTree for WinAccessibility {
    fn describe(&self, element: ElementHandle) -> PlatformResult<ElementSummary> {
        com();
        let el = {
            let map = self.elements.lock().unwrap_or_else(|e| e.into_inner());
            map.get(&element.0)
                .map(|e| e.element.0.clone())
                .ok_or(PlatformError::ElementGone)?
        };
        // SAFETY: live property reads; a failure means the element went away.
        unsafe {
            let name = el.CurrentName().map_err(|_| PlatformError::ElementGone)?;
            let r = el.CurrentBoundingRectangle().ok();
            Ok(ElementSummary {
                name: cap_text(String::from_utf16_lossy(&name), MAX_TEXT_CHARS),
                bounds: r.map(|r| {
                    Rect::new(
                        r.left as f64,
                        r.top as f64,
                        (r.right - r.left) as f64,
                        (r.bottom - r.top) as f64,
                    )
                }),
                enabled: el.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(true),
            })
        }
    }

    fn snapshot(&self, scope: &TreeScope) -> PlatformResult<UiNode> {
        let a = automation()?;
        let req = cache_request(&a)?;
        let mut walk = Walk {
            started: Instant::now(),
            count: 0,
            registry: HashMap::new(),
        };
        let build = |h: HWND| {
            // SAFETY: valid automation, window handle and cache request.
            unsafe { a.ElementFromHandleBuildCache(h, &req) }
                .map_err(os("ElementFromHandleBuildCache"))
        };
        let root = match scope {
            TreeScope::FocusedWindow => {
                // SAFETY: no preconditions.
                let fg = unsafe { GetForegroundWindow() };
                if fg.is_invalid() {
                    return Err(PlatformError::NotFound("focused window".into()));
                }
                walk.node(build(fg)?, 0, false)
            }
            TreeScope::Window(id) => walk.node(build(hwnd(*id))?, 0, false),
            TreeScope::App(app) => {
                let windows = app_windows(app);
                if windows.is_empty() {
                    return Err(PlatformError::NotFound("app has no visible windows".into()));
                }
                let mut children = Vec::new();
                for h in windows {
                    if walk.exhausted() {
                        break;
                    }
                    if let Ok(el) = build(h) {
                        children.push(walk.node(el, 1, false));
                    }
                }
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
        };
        *self.elements.lock().unwrap_or_else(|e| e.into_inner()) = walk.registry;
        Ok(root)
    }
}

fn scroll_amounts(direction: ScrollDirection) -> (ScrollAmount, ScrollAmount) {
    match direction {
        ScrollDirection::Up => (ScrollAmount_NoAmount, ScrollAmount_SmallDecrement),
        ScrollDirection::Down => (ScrollAmount_NoAmount, ScrollAmount_SmallIncrement),
        ScrollDirection::Left => (ScrollAmount_SmallDecrement, ScrollAmount_NoAmount),
        ScrollDirection::Right => (ScrollAmount_SmallIncrement, ScrollAmount_NoAmount),
    }
}

impl ElementActions for WinAccessibility {
    fn perform(&self, element: ElementHandle, action: &ElementAction) -> PlatformResult<()> {
        com();
        let (el, pats) = {
            let map = self.elements.lock().unwrap_or_else(|e| e.into_inner());
            let e = map.get(&element.0).ok_or(PlatformError::ElementGone)?;
            (e.element.0.clone(), e.patterns)
        };
        let gone = |e: ::windows::core::Error| {
            // UIA_E_ELEMENTNOTAVAILABLE
            if e.code().0 as u32 == 0x8004_0201 {
                PlatformError::ElementGone
            } else {
                PlatformError::Os(format!("uia: 0x{:08X}", e.code().0))
            }
        };
        // SAFETY: pattern calls on a live element; errors are mapped, never ignored.
        unsafe {
            match action {
                ElementAction::Press => match press_via(pats) {
                    Some(PressVia::Invoke) => el
                        .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                        .and_then(|p| p.Invoke())
                        .map_err(gone),
                    Some(PressVia::Toggle) => el
                        .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                        .and_then(|p| p.Toggle())
                        .map_err(gone),
                    Some(PressVia::LegacyDefaultAction) => el
                        .GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                            UIA_LegacyIAccessiblePatternId,
                        )
                        .and_then(|p| p.DoDefaultAction())
                        .map_err(gone),
                    None => Err(PlatformError::ActionUnsupported("press")),
                },
                ElementAction::Focus => el.SetFocus().map_err(gone),
                ElementAction::SetValue(text) => el
                    .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                    .and_then(|p| p.SetValue(&::windows::core::BSTR::from(text.as_str())))
                    .map_err(gone),
                ElementAction::Select => el
                    .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                        UIA_SelectionItemPatternId,
                    )
                    .and_then(|p| p.Select())
                    .map_err(gone),
                ElementAction::Expand => el
                    .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                        UIA_ExpandCollapsePatternId,
                    )
                    .and_then(|p| p.Expand())
                    .map_err(gone),
                ElementAction::Collapse => el
                    .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                        UIA_ExpandCollapsePatternId,
                    )
                    .and_then(|p| p.Collapse())
                    .map_err(gone),
                ElementAction::ScrollIntoView => el
                    .GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId)
                    .and_then(|p| p.ScrollIntoView())
                    .map_err(gone),
                ElementAction::Scroll { direction, amount } => {
                    let p = el
                        .GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)
                        .map_err(gone)?;
                    let (h, v) = scroll_amounts(*direction);
                    for _ in 0..(*amount).clamp(1, 50) {
                        p.Scroll(h, v).map_err(gone)?;
                    }
                    Ok(())
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_matching() {
        let path = r"C:\Windows\System32\notepad.exe";
        assert!(app_matches(path, &AppId("notepad.exe".into())));
        assert!(app_matches(
            path,
            &AppId(r"c:\windows\system32\NOTEPAD.EXE".into())
        ));
        assert!(!app_matches(path, &AppId("pad.exe".into())));
    }

    #[test]
    fn stale_handles_are_gone() {
        let r = WinAccessibility::new().perform(ElementHandle(u64::MAX), &ElementAction::Press);
        assert_eq!(r, Err(PlatformError::ElementGone));
    }

    /// Reads the foreground window's tree. Run manually on Windows:
    /// `cargo test -p juvo-core win_uia_smoke -- --ignored --nocapture`
    #[test]
    #[ignore = "reads the real UI Automation tree; run manually"]
    fn win_uia_smoke() {
        let start = Instant::now();
        let tree = WinAccessibility::new()
            .snapshot(&TreeScope::FocusedWindow)
            .unwrap();
        assert!(tree
            .walk()
            .filter(|n| n.role == Role::SecureField)
            .all(|n| n.value.is_none()));
        eprintln!("{} nodes in {:?}", tree.walk().count(), start.elapsed());
    }
}
