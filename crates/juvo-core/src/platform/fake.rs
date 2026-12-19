//! In-memory test double for every platform trait.
//!
//! `FakePlatform` holds a set of named, scripted screens (an accessibility
//! tree plus windows and a solid-colour frame), records every action, and can
//! switch screens when a matching action happens, so tests can exercise
//! plan → act → verify loops without touching the real OS. It never moves the
//! real mouse or presses real keys.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use super::*;
use crate::settings::Hotkey;

/// A scripted screen state.
#[derive(Debug, Clone)]
pub struct FakeScreen {
    /// Accessibility tree of the focused window. Root should be a `Role::Window`.
    pub tree: UiNode,
    /// On-screen windows, front to back. The first focused one is "the" focused window.
    pub windows: Vec<WindowInfo>,
    /// BGRA colour the captured frame is filled with, so tests can tell screens apart.
    pub fill: [u8; 4],
}

/// Everything the fake was asked to do, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum RecordedAction {
    Element {
        element: ElementHandle,
        action: ElementAction,
    },
    MovePointer(Point),
    Click {
        at: Point,
        button: MouseButton,
        count: u8,
    },
    Scroll {
        at: Point,
        direction: ScrollDirection,
        amount: u32,
    },
    KeyChord(Vec<Key>),
    TypeText(String),
    ReleaseAll,
    Launch(AppRef),
    Activate(AppId),
    /// An app was asked to quit.
    Quit(AppId),
    ShowOverlay(OverlayScene),
    ClearOverlay,
    /// Input sent only to one process.
    Targeted {
        pid: u32,
        input: Box<RecordedAction>,
    },
    System(SystemCommand),
}

impl RecordedAction {
    /// True for actions that would use the real mouse or keyboard on a real platform.
    pub fn is_raw_input(&self) -> bool {
        matches!(
            self,
            RecordedAction::MovePointer(_)
                | RecordedAction::Click { .. }
                | RecordedAction::Scroll { .. }
                | RecordedAction::KeyChord(_)
                | RecordedAction::TypeText(_)
        )
    }
}

/// What makes a scripted screen change.
#[derive(Debug, Clone, PartialEq)]
pub enum Trigger {
    /// An accessibility action of this kind on this element.
    Element {
        element: ElementHandle,
        kind: ElementActionKind,
    },
    /// A raw click landing inside this element's bounds.
    ClickOn(ElementHandle),
    /// This exact key chord.
    Keys(Vec<Key>),
    /// Launching an app with this name or id.
    Launch(String),
}

/// Operations that can be made to fail once with [`FakePlatform::fail_next`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FakeOp {
    Capture,
    Snapshot,
    Perform,
    RawInput,
    Launch,
    Secret,
    Microphone,
    Hotkey,
}

struct Transition {
    from: String,
    trigger: Trigger,
    to: String,
}

struct State {
    displays: Vec<DisplayInfo>,
    screens: HashMap<String, FakeScreen>,
    current: Option<String>,
    transitions: Vec<Transition>,
    actions: Vec<RecordedAction>,
    apps: Vec<AppInfo>,
    running: Vec<AppId>,
    secrets: HashMap<String, Secret>,
    permissions: HashMap<Permission, PermissionStatus>,
    failures: HashMap<FakeOp, PlatformError>,
    overlay: OverlayScene,
    captures: u64,
    hotkey: Option<Hotkey>,
    microphone_opens: u64,
}

/// In-memory platform for tests. Cheap to clone; clones share state.
#[derive(Clone)]
pub struct FakePlatform {
    state: Arc<Mutex<State>>,
    listener: Arc<Mutex<Option<UserInputListener>>>,
    hotkey_listener: Arc<Mutex<Option<HotkeyListener>>>,
    /// Present while the microphone is open.
    mic_listener: Arc<Mutex<Option<MicListener>>>,
}

impl Default for FakePlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl FakePlatform {
    /// One 1440×900 display at 2× scale, every permission granted, no screens.
    pub fn new() -> Self {
        let display = DisplayInfo {
            id: DisplayId(1),
            bounds: Rect::new(0.0, 0.0, 1440.0, 900.0),
            scale: 2.0,
            primary: true,
        };
        Self {
            state: Arc::new(Mutex::new(State {
                displays: vec![display],
                screens: HashMap::new(),
                current: None,
                transitions: Vec::new(),
                actions: Vec::new(),
                apps: Vec::new(),
                running: Vec::new(),
                secrets: HashMap::new(),
                permissions: HashMap::new(),
                failures: HashMap::new(),
                overlay: OverlayScene::default(),
                captures: 0,
                hotkey: None,
                microphone_opens: 0,
            })),
            listener: Arc::new(Mutex::new(None)),
            hotkey_listener: Arc::new(Mutex::new(None)),
            mic_listener: Arc::new(Mutex::new(None)),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // A panicking test must not poison every later assertion.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ---- scripting -------------------------------------------------------

    /// Adds a screen. The first screen added becomes current.
    pub fn add_screen(&self, name: impl Into<String>, screen: FakeScreen) -> &Self {
        let name = name.into();
        let mut s = self.lock();
        if s.current.is_none() {
            s.current = Some(name.clone());
        }
        s.screens.insert(name, screen);
        self
    }

    /// Switches to a screen. Panics if it does not exist (test bug).
    pub fn set_screen(&self, name: &str) {
        let mut s = self.lock();
        assert!(s.screens.contains_key(name), "unknown fake screen {name:?}");
        s.current = Some(name.to_owned());
    }

    pub fn current_screen(&self) -> Option<String> {
        self.lock().current.clone()
    }

    /// When on screen `from` and `trigger` happens, move to screen `to`.
    pub fn on(&self, from: &str, trigger: Trigger, to: &str) -> &Self {
        self.lock().transitions.push(Transition {
            from: from.to_owned(),
            trigger,
            to: to.to_owned(),
        });
        self
    }

    /// Registers an installed app that `launch` can find by name or id.
    pub fn add_app(&self, app: AppInfo) -> &Self {
        self.lock().apps.push(app);
        self
    }

    pub fn set_displays(&self, displays: Vec<DisplayInfo>) {
        self.lock().displays = displays;
    }

    pub fn set_permission(&self, permission: Permission, status: PermissionStatus) {
        self.lock().permissions.insert(permission, status);
    }

    /// Makes the next call of `op` fail with `error`.
    pub fn fail_next(&self, op: FakeOp, error: PlatformError) {
        self.lock().failures.insert(op, error);
    }

    /// Delivers a simulated real-user input event to the listener, if any.
    pub fn simulate_user_input(&self, kind: UserInputKind) {
        let guard = self.listener.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(listener) = guard.as_ref() {
            listener(UserInputEvent {
                kind,
                at: Instant::now(),
            });
        }
    }

    /// Delivers a press or release of the registered hotkey, if any.
    pub fn simulate_hotkey(&self, event: HotkeyEvent) {
        let guard = self
            .hotkey_listener
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(listener) = guard.as_ref() {
            listener(event);
        }
    }

    /// Delivers sound to whoever has the microphone open.
    pub fn simulate_sound(&self, samples: &[f32]) {
        self.mic_event(MicEvent::Samples(samples.to_vec()));
    }

    /// The microphone goes away while open, e.g. unplugged.
    pub fn simulate_microphone_lost(&self, error: PlatformError) {
        self.mic_event(MicEvent::Lost(error));
    }

    fn mic_event(&self, event: MicEvent) {
        let mut guard = self.mic_listener.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(listener) = guard.as_mut() {
            listener(event);
        }
    }

    // ---- inspection ------------------------------------------------------

    pub fn hotkey(&self) -> Option<Hotkey> {
        self.lock().hotkey.clone()
    }

    pub fn is_microphone_open(&self) -> bool {
        self.mic_listener
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    /// How often the microphone was opened so far.
    pub fn microphone_open_count(&self) -> u64 {
        self.lock().microphone_opens
    }

    pub fn actions(&self) -> Vec<RecordedAction> {
        self.lock().actions.clone()
    }

    pub fn take_actions(&self) -> Vec<RecordedAction> {
        std::mem::take(&mut self.lock().actions)
    }

    pub fn overlay(&self) -> OverlayScene {
        self.lock().overlay.clone()
    }

    /// The current value of a field, looking at the current screen first and
    /// then at the others (a form stays readable after it was submitted).
    /// Never the value of a secure field.
    pub fn value_of(&self, element: ElementHandle) -> Option<String> {
        let s = self.lock();
        let read = |screen: &FakeScreen| {
            screen
                .tree
                .walk()
                .find(|n| n.handle == element && !n.states.secure)
                .and_then(|n| n.value.clone())
        };
        let current = Self::screen(&s).ok().and_then(read);
        current.or_else(|| s.screens.values().find_map(read))
    }

    pub fn capture_count(&self) -> u64 {
        self.lock().captures
    }

    pub fn running_app_ids(&self) -> Vec<AppId> {
        self.lock().running.clone()
    }

    pub fn has_user_input_listener(&self) -> bool {
        self.listener
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    // ---- internals -------------------------------------------------------

    fn take_failure(s: &mut State, op: FakeOp) -> PlatformResult<()> {
        match s.failures.remove(&op) {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    fn screen(s: &State) -> PlatformResult<&FakeScreen> {
        s.current
            .as_ref()
            .and_then(|n| s.screens.get(n))
            .ok_or_else(|| PlatformError::NotFound("no fake screen set".into()))
    }

    fn screen_mut(s: &mut State) -> PlatformResult<&mut FakeScreen> {
        let name = s
            .current
            .clone()
            .ok_or_else(|| PlatformError::NotFound("no fake screen set".into()))?;
        s.screens
            .get_mut(&name)
            .ok_or_else(|| PlatformError::NotFound("no fake screen set".into()))
    }

    fn fire(s: &mut State, matches: impl Fn(&Trigger) -> bool) {
        let Some(current) = s.current.clone() else {
            return;
        };
        if let Some(t) = s
            .transitions
            .iter()
            .find(|t| t.from == current && matches(&t.trigger))
        {
            s.current = Some(t.to.clone());
        }
    }

    fn find(tree: &mut UiNode, handle: ElementHandle) -> Option<&mut UiNode> {
        if tree.handle == handle {
            return Some(tree);
        }
        tree.children.iter_mut().find_map(|c| Self::find(c, handle))
    }

    /// Moves keyboard focus to `handle`, as clicking or focusing a field does.
    fn focus(tree: &mut UiNode, handle: ElementHandle) {
        for_each_mut(tree, &mut |n| n.states.focused = n.handle == handle);
    }

    /// A click puts the cursor into the field under it.
    fn focus_at(s: &mut State, at: Point) {
        let Ok(screen) = Self::screen_mut(s) else {
            return;
        };
        let hit = screen
            .tree
            .walk()
            .filter(|n| n.bounds.is_some_and(|b| b.contains(at)))
            .filter(|n| n.supports(ElementActionKind::Focus))
            .last()
            .map(|n| n.handle);
        if let Some(h) = hit {
            Self::focus(&mut screen.tree, h);
        }
    }

    /// Typed characters land in the focused field, after what is there.
    fn insert_text(s: &mut State, text: &str) {
        let Ok(screen) = Self::screen_mut(s) else {
            return;
        };
        for_each_mut(&mut screen.tree, &mut |n| {
            if n.states.focused && !n.states.secure && n.supports(ElementActionKind::SetValue) {
                n.value.get_or_insert_default().push_str(text);
            }
        });
    }

    fn focused_window(screen: &FakeScreen) -> Option<&WindowInfo> {
        screen.windows.iter().find(|w| w.focused)
    }
}

impl ScreenSource for FakePlatform {
    fn displays(&self) -> PlatformResult<Vec<DisplayInfo>> {
        Ok(self.lock().displays.clone())
    }

    fn capture(&self, target: CaptureTarget) -> PlatformResult<Frame> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::Capture)?;
        let fill = Self::screen(&s)?.fill;
        let (bounds, scale) = match target {
            CaptureTarget::Display(id) => {
                let d = s
                    .displays
                    .iter()
                    .find(|d| d.id == id)
                    .ok_or_else(|| PlatformError::NotFound(format!("display {}", id.0)))?;
                (d.bounds, d.scale)
            }
            CaptureTarget::Window(id) => {
                let w = Self::screen(&s)?
                    .windows
                    .iter()
                    .find(|w| w.id == id)
                    .ok_or_else(|| PlatformError::NotFound(format!("window {}", id.0)))?;
                (w.bounds, 1.0)
            }
        };
        let width = (bounds.width * scale).round() as u32;
        let height = (bounds.height * scale).round() as u32;
        let pixels: Vec<u8> = fill.repeat(width as usize * height as usize);
        s.captures += 1;
        Ok(Frame {
            target,
            width,
            height,
            bounds,
            pixels: pixels.into(),
            captured_at: Instant::now(),
        })
    }
}

impl AccessibilityTree for FakePlatform {
    fn describe(&self, element: ElementHandle) -> PlatformResult<ElementSummary> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::Snapshot)?;
        let screen = Self::screen(&s)?;
        let n = screen
            .tree
            .walk()
            .find(|n| n.handle == element)
            .ok_or(PlatformError::ElementGone)?;
        Ok(ElementSummary {
            name: n.name.clone(),
            bounds: n.bounds,
            enabled: n.states.enabled,
        })
    }

    fn snapshot(&self, scope: &TreeScope) -> PlatformResult<UiNode> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::Snapshot)?;
        let screen = Self::screen(&s)?;
        let focused = Self::focused_window(screen);
        let in_scope = match scope {
            TreeScope::FocusedWindow => true,
            TreeScope::Window(id) => focused.is_some_and(|w| w.id == *id),
            TreeScope::App(app) => focused.is_some_and(|w| &w.app == app),
        };
        if !in_scope {
            return Err(PlatformError::NotFound("scope not on fake screen".into()));
        }
        let mut tree = screen.tree.clone();
        // Enforce the contract real implementations must follow.
        for_each_mut(&mut tree, &mut |n| {
            if n.states.secure || n.role == Role::SecureField {
                n.value = None;
            }
        });
        Ok(match scope {
            TreeScope::App(_) => UiNode {
                handle: ElementHandle(0),
                role: Role::Group,
                name: String::new(),
                value: None,
                bounds: None,
                states: ElementStates::default(),
                actions: vec![],
                children: vec![tree],
            },
            _ => tree,
        })
    }
}

fn for_each_mut(node: &mut UiNode, f: &mut impl FnMut(&mut UiNode)) {
    f(node);
    for c in &mut node.children {
        for_each_mut(c, f);
    }
}

impl ElementActions for FakePlatform {
    fn perform(&self, element: ElementHandle, action: &ElementAction) -> PlatformResult<()> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::Perform)?;
        let screen = Self::screen_mut(&mut s)?;
        let node = Self::find(&mut screen.tree, element).ok_or(PlatformError::ElementGone)?;
        if !node.supports(action.kind()) {
            return Err(PlatformError::ActionUnsupported(kind_name(action.kind())));
        }
        match action {
            ElementAction::SetValue(v) if !node.states.secure => node.value = Some(v.clone()),
            ElementAction::Focus => Self::focus(&mut screen.tree, element),
            ElementAction::Expand => node.states.expanded = Some(true),
            ElementAction::Collapse => node.states.expanded = Some(false),
            ElementAction::Select => node.states.selected = true,
            _ => {}
        }
        s.actions.push(RecordedAction::Element {
            element,
            action: action.clone(),
        });
        let kind = action.kind();
        Self::fire(&mut s, |t| *t == Trigger::Element { element, kind });
        Ok(())
    }
}

fn kind_name(kind: ElementActionKind) -> &'static str {
    match kind {
        ElementActionKind::Press => "press",
        ElementActionKind::Focus => "focus",
        ElementActionKind::SetValue => "set_value",
        ElementActionKind::Select => "select",
        ElementActionKind::Expand => "expand",
        ElementActionKind::Collapse => "collapse",
        ElementActionKind::ScrollIntoView => "scroll_into_view",
        ElementActionKind::Scroll => "scroll",
    }
}

impl RawInput for FakePlatform {
    fn move_pointer(&self, to: Point) -> PlatformResult<()> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::RawInput)?;
        s.actions.push(RecordedAction::MovePointer(to));
        Ok(())
    }

    fn click(&self, at: Point, button: MouseButton, count: u8) -> PlatformResult<()> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::RawInput)?;
        s.actions.push(RecordedAction::Click { at, button, count });
        Self::focus_at(&mut s, at);
        let hit: Vec<ElementHandle> = Self::screen(&s)
            .map(|scr| {
                scr.tree
                    .walk()
                    .filter(|n| n.bounds.is_some_and(|b| b.contains(at)))
                    .map(|n| n.handle)
                    .collect()
            })
            .unwrap_or_default();
        Self::fire(
            &mut s,
            |t| matches!(t, Trigger::ClickOn(h) if hit.contains(h)),
        );
        Ok(())
    }

    fn scroll(&self, at: Point, direction: ScrollDirection, amount: u32) -> PlatformResult<()> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::RawInput)?;
        s.actions.push(RecordedAction::Scroll {
            at,
            direction,
            amount,
        });
        Ok(())
    }

    fn key_chord(&self, keys: &[Key]) -> PlatformResult<()> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::RawInput)?;
        s.actions.push(RecordedAction::KeyChord(keys.to_vec()));
        Self::fire(
            &mut s,
            |t| matches!(t, Trigger::Keys(k) if k.as_slice() == keys),
        );
        Ok(())
    }

    fn type_text(&self, text: &str) -> PlatformResult<()> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::RawInput)?;
        s.actions.push(RecordedAction::TypeText(text.to_owned()));
        Self::insert_text(&mut s, text);
        Ok(())
    }

    fn release_all(&self) -> PlatformResult<()> {
        self.lock().actions.push(RecordedAction::ReleaseAll);
        Ok(())
    }
}

impl TargetedInput for FakePlatform {
    fn targeted_click(
        &self,
        pid: u32,
        at: Point,
        button: MouseButton,
        count: u8,
    ) -> PlatformResult<()> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::RawInput)?;
        let input = Box::new(RecordedAction::Click { at, button, count });
        s.actions.push(RecordedAction::Targeted { pid, input });
        Self::focus_at(&mut s, at);
        let hit: Vec<ElementHandle> = Self::screen(&s)
            .map(|scr| {
                scr.tree
                    .walk()
                    .filter(|n| n.bounds.is_some_and(|b| b.contains(at)))
                    .map(|n| n.handle)
                    .collect()
            })
            .unwrap_or_default();
        Self::fire(
            &mut s,
            |t| matches!(t, Trigger::ClickOn(h) if hit.contains(h)),
        );
        Ok(())
    }

    fn targeted_scroll(
        &self,
        pid: u32,
        at: Point,
        direction: ScrollDirection,
        amount: u32,
    ) -> PlatformResult<()> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::RawInput)?;
        let input = Box::new(RecordedAction::Scroll {
            at,
            direction,
            amount,
        });
        s.actions.push(RecordedAction::Targeted { pid, input });
        Ok(())
    }

    fn targeted_key_chord(&self, pid: u32, keys: &[Key]) -> PlatformResult<()> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::RawInput)?;
        s.actions.push(RecordedAction::Targeted {
            pid,
            input: Box::new(RecordedAction::KeyChord(keys.to_vec())),
        });
        Self::fire(
            &mut s,
            |t| matches!(t, Trigger::Keys(k) if k.as_slice() == keys),
        );
        Ok(())
    }

    fn targeted_type_text(&self, pid: u32, text: &str) -> PlatformResult<()> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::RawInput)?;
        s.actions.push(RecordedAction::Targeted {
            pid,
            input: Box::new(RecordedAction::TypeText(text.to_owned())),
        });
        Self::insert_text(&mut s, text);
        Ok(())
    }
}

impl UserInputMonitor for FakePlatform {
    fn set_user_input_listener(&self, listener: UserInputListener) -> PlatformResult<()> {
        *self.listener.lock().unwrap_or_else(|e| e.into_inner()) = Some(listener);
        Ok(())
    }

    fn clear_user_input_listener(&self) -> PlatformResult<()> {
        *self.listener.lock().unwrap_or_else(|e| e.into_inner()) = None;
        Ok(())
    }
}

impl AppControl for FakePlatform {
    fn launch(&self, app: &AppRef) -> PlatformResult<AppInfo> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::Launch)?;
        let found = s
            .apps
            .iter()
            .find(|a| match app {
                AppRef::Id(id) => &a.id == id,
                AppRef::Name(n) => a.name.eq_ignore_ascii_case(n),
            })
            .cloned()
            .ok_or_else(|| PlatformError::NotFound("app".into()))?;
        if !s.running.contains(&found.id) {
            s.running.push(found.id.clone());
        }
        s.actions.push(RecordedAction::Launch(app.clone()));
        let (name, id) = (found.name.clone(), found.id.0.clone());
        Self::fire(
            &mut s,
            |t| matches!(t, Trigger::Launch(x) if *x == name || *x == id),
        );
        Ok(found)
    }

    fn activate(&self, app: &AppId) -> PlatformResult<()> {
        let mut s = self.lock();
        if !s.running.contains(app) {
            return Err(PlatformError::NotFound("app not running".into()));
        }
        s.actions.push(RecordedAction::Activate(app.clone()));
        Ok(())
    }

    fn quit(&self, app: &AppRef) -> PlatformResult<AppInfo> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::Launch)?;
        let found = s
            .apps
            .iter()
            .filter(|a| s.running.contains(&a.id))
            .find(|a| match app {
                AppRef::Id(id) => &a.id == id,
                AppRef::Name(n) => a.name.eq_ignore_ascii_case(n),
            })
            .cloned()
            .ok_or_else(|| PlatformError::NotFound("app not running".into()))?;
        s.running.retain(|id| id != &found.id);
        s.actions.push(RecordedAction::Quit(found.id.clone()));
        Ok(found)
    }

    fn running_apps(&self) -> PlatformResult<Vec<AppInfo>> {
        let s = self.lock();
        Ok(s.apps
            .iter()
            .filter(|a| s.running.contains(&a.id))
            .cloned()
            .collect())
    }

    fn windows(&self) -> PlatformResult<Vec<WindowInfo>> {
        let s = self.lock();
        Ok(Self::screen(&s)
            .map(|scr| scr.windows.clone())
            .unwrap_or_default())
    }

    fn focused_window(&self) -> PlatformResult<Option<WindowInfo>> {
        let s = self.lock();
        Ok(Self::screen(&s)
            .ok()
            .and_then(|scr| Self::focused_window(scr).cloned()))
    }
}

impl Overlay for FakePlatform {
    fn show_overlay(&self, scene: &OverlayScene) -> PlatformResult<()> {
        let mut s = self.lock();
        s.overlay = scene.clone();
        s.actions.push(RecordedAction::ShowOverlay(scene.clone()));
        Ok(())
    }

    fn clear_overlay(&self) -> PlatformResult<()> {
        let mut s = self.lock();
        s.overlay = OverlayScene::default();
        s.actions.push(RecordedAction::ClearOverlay);
        Ok(())
    }
}

impl SecretStore for FakePlatform {
    fn get_secret(&self, key: &str) -> PlatformResult<Option<Secret>> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::Secret)?;
        Ok(s.secrets.get(key).cloned())
    }

    fn set_secret(&self, key: &str, value: &Secret) -> PlatformResult<()> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::Secret)?;
        s.secrets.insert(key.to_owned(), value.clone());
        Ok(())
    }

    fn delete_secret(&self, key: &str) -> PlatformResult<()> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::Secret)?;
        s.secrets.remove(key);
        Ok(())
    }
}

impl SystemControl for FakePlatform {
    fn system(&self, command: SystemCommand) -> PlatformResult<()> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::RawInput)?;
        s.actions.push(RecordedAction::System(command));
        Ok(())
    }
}

impl Permissions for FakePlatform {
    fn permission_status(&self, permission: Permission) -> PlatformResult<PermissionStatus> {
        Ok(self
            .lock()
            .permissions
            .get(&permission)
            .copied()
            .unwrap_or(PermissionStatus::Granted))
    }

    fn request_permission(&self, permission: Permission) -> PlatformResult<()> {
        let mut s = self.lock();
        let entry = s
            .permissions
            .entry(permission)
            .or_insert(PermissionStatus::Granted);
        if *entry == PermissionStatus::NotDetermined {
            *entry = PermissionStatus::Granted;
        }
        Ok(())
    }
}

impl GlobalHotkey for FakePlatform {
    fn set_hotkey(&self, hotkey: &Hotkey, listener: HotkeyListener) -> PlatformResult<()> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::Hotkey)?;
        s.hotkey = Some(hotkey.clone());
        *self
            .hotkey_listener
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(listener);
        Ok(())
    }

    fn clear_hotkey(&self) -> PlatformResult<()> {
        self.lock().hotkey = None;
        *self
            .hotkey_listener
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        Ok(())
    }
}

impl Microphone for FakePlatform {
    fn open_microphone(&self, listener: MicListener) -> PlatformResult<MicSession> {
        let mut s = self.lock();
        Self::take_failure(&mut s, FakeOp::Microphone)?;
        s.microphone_opens += 1;
        *self.mic_listener.lock().unwrap_or_else(|e| e.into_inner()) = Some(listener);
        let open = self.mic_listener.clone();
        Ok(MicSession::new(move || {
            *open.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }))
    }
}

// ---- tree-building helpers -----------------------------------------------

/// Builder for fake UI nodes: `el(1, Role::Button, "Send").at(..).can(&[Press])`.
pub fn el(handle: u64, role: Role, name: &str) -> UiNode {
    let secure = role == Role::SecureField;
    UiNode {
        handle: ElementHandle(handle),
        role,
        name: name.to_owned(),
        value: None,
        bounds: None,
        states: ElementStates {
            enabled: true,
            visible: true,
            secure,
            ..Default::default()
        },
        actions: vec![],
        children: vec![],
    }
}

/// Chainable setters for [`el`].
pub trait UiNodeExt: Sized {
    fn at(self, x: f64, y: f64, w: f64, h: f64) -> Self;
    fn can(self, actions: &[ElementActionKind]) -> Self;
    fn value(self, v: &str) -> Self;
    fn disabled(self) -> Self;
    fn hidden(self) -> Self;
    fn child(self, c: UiNode) -> Self;
    fn children(self, cs: impl IntoIterator<Item = UiNode>) -> Self;
}

impl UiNodeExt for UiNode {
    fn at(mut self, x: f64, y: f64, w: f64, h: f64) -> Self {
        self.bounds = Some(Rect::new(x, y, w, h));
        self
    }
    fn can(mut self, actions: &[ElementActionKind]) -> Self {
        self.actions = actions.to_vec();
        self
    }
    fn value(mut self, v: &str) -> Self {
        self.value = Some(v.to_owned());
        self
    }
    fn disabled(mut self) -> Self {
        self.states.enabled = false;
        self
    }
    fn hidden(mut self) -> Self {
        self.states.visible = false;
        self
    }
    fn child(mut self, c: UiNode) -> Self {
        self.children.push(c);
        self
    }
    fn children(mut self, cs: impl IntoIterator<Item = UiNode>) -> Self {
        self.children.extend(cs);
        self
    }
}

/// Process id every fake window reports.
pub const FAKE_PID: u32 = 4242;

/// A focused window for fake screens.
pub fn window(id: u64, app: &str, title: &str, bounds: Rect) -> WindowInfo {
    WindowInfo {
        id: WindowId(id),
        app: AppId(app.to_owned()),
        pid: FAKE_PID,
        title: title.to_owned(),
        bounds,
        focused: true,
        elevated: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use ElementActionKind::*;

    const APP: &str = "app.juvo.fixture";

    fn compose_screen() -> FakeScreen {
        let tree = el(1, Role::Window, "Compose")
            .at(0.0, 0.0, 800.0, 600.0)
            .child(
                el(2, Role::TextField, "To")
                    .at(10.0, 10.0, 300.0, 24.0)
                    .can(&[Focus, SetValue]),
            )
            .child(
                el(3, Role::SecureField, "Password")
                    .at(10.0, 40.0, 300.0, 24.0)
                    .value("hunter2"),
            )
            .child(
                el(4, Role::Button, "Send")
                    .at(10.0, 80.0, 80.0, 24.0)
                    .can(&[Press]),
            );
        FakeScreen {
            tree,
            windows: vec![window(
                100,
                APP,
                "Compose",
                Rect::new(0.0, 0.0, 800.0, 600.0),
            )],
            fill: [10, 20, 30, 255],
        }
    }

    fn sent_screen() -> FakeScreen {
        FakeScreen {
            tree: el(1, Role::Window, "Sent").child(el(5, Role::StaticText, "Message sent")),
            windows: vec![window(100, APP, "Sent", Rect::new(0.0, 0.0, 800.0, 600.0))],
            fill: [0, 255, 0, 255],
        }
    }

    fn fake() -> FakePlatform {
        let p = FakePlatform::new();
        p.add_screen("compose", compose_screen())
            .add_screen("sent", sent_screen());
        p
    }

    #[test]
    fn usable_as_platform_trait_object() {
        let p: Box<dyn Platform> = Box::new(fake());
        assert!(p.snapshot(&TreeScope::FocusedWindow).is_ok());
    }

    #[test]
    fn first_screen_is_current() {
        assert_eq!(fake().current_screen().as_deref(), Some("compose"));
    }

    #[test]
    fn snapshot_never_exposes_secure_values() {
        let tree = fake().snapshot(&TreeScope::FocusedWindow).unwrap();
        let pw = tree.walk().find(|n| n.handle == ElementHandle(3)).unwrap();
        assert_eq!(pw.value, None);
        assert!(pw.states.secure);
    }

    #[test]
    fn perform_records_and_updates_value() {
        let p = fake();
        p.perform(
            ElementHandle(2),
            &ElementAction::SetValue("priya@example.com".into()),
        )
        .unwrap();
        let tree = p.snapshot(&TreeScope::FocusedWindow).unwrap();
        let to = tree.walk().find(|n| n.handle == ElementHandle(2)).unwrap();
        assert_eq!(to.value.as_deref(), Some("priya@example.com"));
        assert_eq!(p.actions().len(), 1);
    }

    #[test]
    fn perform_rejects_unsupported_and_missing() {
        let p = fake();
        assert_eq!(
            p.perform(ElementHandle(4), &ElementAction::SetValue("x".into())),
            Err(PlatformError::ActionUnsupported("set_value"))
        );
        assert_eq!(
            p.perform(ElementHandle(99), &ElementAction::Press),
            Err(PlatformError::ElementGone)
        );
        assert!(p.actions().is_empty());
    }

    #[test]
    fn element_trigger_switches_screen() {
        let p = fake();
        p.on(
            "compose",
            Trigger::Element {
                element: ElementHandle(4),
                kind: Press,
            },
            "sent",
        );
        p.perform(ElementHandle(4), &ElementAction::Press).unwrap();
        assert_eq!(p.current_screen().as_deref(), Some("sent"));
        assert_eq!(
            p.perform(ElementHandle(4), &ElementAction::Press),
            Err(PlatformError::ElementGone)
        );
    }

    #[test]
    fn click_trigger_uses_bounds() {
        let p = fake();
        p.on("compose", Trigger::ClickOn(ElementHandle(4)), "sent");
        p.click(Point::new(500.0, 500.0), MouseButton::Left, 1)
            .unwrap();
        assert_eq!(p.current_screen().as_deref(), Some("compose"));
        p.click(Point::new(20.0, 90.0), MouseButton::Left, 1)
            .unwrap();
        assert_eq!(p.current_screen().as_deref(), Some("sent"));
        assert!(p.actions().iter().all(RecordedAction::is_raw_input));
    }

    #[test]
    fn typing_lands_in_the_clicked_field() {
        let p = fake();
        p.type_text("lost").unwrap();
        assert_eq!(p.value_of(ElementHandle(2)), None);
        p.click(Point::new(20.0, 20.0), MouseButton::Left, 1)
            .unwrap();
        p.type_text("priya@").unwrap();
        p.targeted_type_text(FAKE_PID, "example.com").unwrap();
        assert_eq!(
            p.value_of(ElementHandle(2)).as_deref(),
            Some("priya@example.com")
        );
        // Still readable once the form is gone; secure values never are.
        p.set_screen("sent");
        assert!(p.value_of(ElementHandle(2)).is_some());
        assert_eq!(p.value_of(ElementHandle(3)), None);
    }

    #[test]
    fn key_trigger() {
        let p = fake();
        p.on(
            "compose",
            Trigger::Keys(vec![Key::Ctrl, Key::Enter]),
            "sent",
        );
        p.key_chord(&[Key::Ctrl, Key::Enter]).unwrap();
        assert_eq!(p.current_screen().as_deref(), Some("sent"));
    }

    #[test]
    fn capture_fills_frame_per_screen() {
        let p = fake();
        let f = p.capture(CaptureTarget::Display(DisplayId(1))).unwrap();
        assert!(f.is_well_formed());
        assert_eq!((f.width, f.height), (2880, 1800));
        assert_eq!(&f.pixels[..4], &[10, 20, 30, 255]);
        let w = p.capture(CaptureTarget::Window(WindowId(100))).unwrap();
        assert_eq!((w.width, w.height), (800, 600));
        assert_eq!(p.capture_count(), 2);
        assert!(p.capture(CaptureTarget::Display(DisplayId(9))).is_err());
    }

    #[test]
    fn fail_next_fails_once() {
        let p = fake();
        p.fail_next(FakeOp::Snapshot, PlatformError::Timeout);
        assert_eq!(
            p.snapshot(&TreeScope::FocusedWindow),
            Err(PlatformError::Timeout)
        );
        assert!(p.snapshot(&TreeScope::FocusedWindow).is_ok());
    }

    #[test]
    fn scopes() {
        let p = fake();
        assert!(p.snapshot(&TreeScope::Window(WindowId(100))).is_ok());
        assert!(p.snapshot(&TreeScope::Window(WindowId(7))).is_err());
        let app = p.snapshot(&TreeScope::App(AppId(APP.into()))).unwrap();
        assert_eq!(app.role, Role::Group);
        assert!(p.snapshot(&TreeScope::App(AppId("other".into()))).is_err());
    }

    #[test]
    fn user_input_reaches_listener() {
        let p = fake();
        let count = Arc::new(AtomicUsize::new(0));
        let c = count.clone();
        p.set_user_input_listener(Box::new(move |e| {
            assert_eq!(e.kind, UserInputKind::Escape);
            c.fetch_add(1, Ordering::SeqCst);
        }))
        .unwrap();
        p.simulate_user_input(UserInputKind::Escape);
        p.clear_user_input_listener().unwrap();
        p.simulate_user_input(UserInputKind::Escape);
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn launch_and_activate() {
        let p = fake();
        p.add_app(AppInfo {
            id: AppId("com.example.calc".into()),
            name: "Calculator".into(),
            pid: 42,
        });
        assert!(p.activate(&AppId("com.example.calc".into())).is_err());
        let a = p.launch(&AppRef::Name("calculator".into())).unwrap();
        assert_eq!(a.pid, 42);
        assert!(p.activate(&a.id).is_ok());
        assert_eq!(p.running_apps().unwrap().len(), 1);
        assert!(p.launch(&AppRef::Name("Nope".into())).is_err());
    }

    #[test]
    fn secrets_roundtrip() {
        let p = fake();
        assert_eq!(p.get_secret("k").unwrap(), None);
        p.set_secret("k", &Secret::new("v")).unwrap();
        assert_eq!(p.get_secret("k").unwrap().unwrap().expose(), "v");
        p.delete_secret("k").unwrap();
        p.delete_secret("k").unwrap();
        assert_eq!(p.get_secret("k").unwrap(), None);
    }

    #[test]
    fn permissions_default_granted_and_request_resolves() {
        let p = fake();
        assert_eq!(
            p.permission_status(Permission::Accessibility).unwrap(),
            PermissionStatus::Granted
        );
        p.set_permission(Permission::Microphone, PermissionStatus::NotDetermined);
        p.request_permission(Permission::Microphone).unwrap();
        assert_eq!(
            p.permission_status(Permission::Microphone).unwrap(),
            PermissionStatus::Granted
        );
        p.set_permission(Permission::ScreenRecording, PermissionStatus::Denied);
        p.request_permission(Permission::ScreenRecording).unwrap();
        assert_eq!(
            p.permission_status(Permission::ScreenRecording).unwrap(),
            PermissionStatus::Denied
        );
    }

    #[test]
    fn overlay_and_take_actions() {
        let p = fake();
        let scene = OverlayScene {
            items: vec![OverlayItem::Halo {
                rect: Rect::new(0.0, 0.0, 1.0, 1.0),
            }],
        };
        p.show_overlay(&scene).unwrap();
        assert_eq!(p.overlay(), scene);
        p.clear_overlay().unwrap();
        assert!(p.overlay().items.is_empty());
        assert_eq!(p.take_actions().len(), 2);
        assert!(p.actions().is_empty());
    }
}

/// A scripted model of the fixture page (`fixture.html`), shared by
/// end-to-end tests. Screens: `fixture`, `fixture-saved`,
/// `fixture-delete-dialog`, `fixture-deleted`.
pub mod fixture {
    use super::*;
    use crate::platform::ElementActionKind::*;

    pub const APP: &str = "app.juvo.desktop";
    /// Same value the real fixture page puts in its password field.
    pub const SECRET: &str = "fixture-secret-7Q9";

    pub const NAME: ElementHandle = ElementHandle(10);
    pub const PASSWORD: ElementHandle = ElementHandle(11);
    pub const REMEMBER: ElementHandle = ElementHandle(12);
    pub const SAVE: ElementHandle = ElementHandle(13);
    pub const DELETE: ElementHandle = ElementHandle(14);
    pub const CONFIRM_DELETE: ElementHandle = ElementHandle(30);
    pub const CANCEL: ElementHandle = ElementHandle(31);

    fn base(status: &str, dialog: bool) -> UiNode {
        let mut win = el(1, Role::Window, "Juvo Fixture")
            .at(100.0, 100.0, 480.0, 560.0)
            .child(el(2, Role::StaticText, "Juvo Fixture").at(124.0, 120.0, 200.0, 30.0))
            .child(
                el(3, Role::Group, "Profile")
                    .at(124.0, 160.0, 320.0, 200.0)
                    .child(
                        el(10, Role::TextField, "Name")
                            .at(130.0, 170.0, 200.0, 24.0)
                            .can(&[Focus, SetValue]),
                    )
                    .child(
                        el(11, Role::SecureField, "Password")
                            .at(130.0, 200.0, 200.0, 24.0)
                            .value(SECRET)
                            .can(&[Focus, SetValue]),
                    )
                    .child(
                        el(12, Role::CheckBox, "Remember me")
                            .at(130.0, 230.0, 120.0, 20.0)
                            .can(&[Press]),
                    )
                    .child(
                        el(13, Role::Button, "Save")
                            .at(130.0, 260.0, 80.0, 28.0)
                            .can(&[Press]),
                    )
                    .child(
                        el(14, Role::Button, "Delete account")
                            .at(220.0, 260.0, 120.0, 28.0)
                            .can(&[Press]),
                    ),
            )
            .child(
                el(4, Role::List, "Items")
                    .at(124.0, 380.0, 320.0, 90.0)
                    .child(
                        el(20, Role::Button, "First item")
                            .at(130.0, 385.0, 150.0, 24.0)
                            .can(&[Press]),
                    )
                    .child(
                        el(21, Role::Button, "Second item")
                            .at(130.0, 415.0, 150.0, 24.0)
                            .can(&[Press]),
                    )
                    .child(
                        el(22, Role::Button, "Third item")
                            .at(130.0, 445.0, 150.0, 24.0)
                            .can(&[Press]),
                    ),
            );
        if !status.is_empty() {
            win = win.child(el(5, Role::StaticText, status).at(124.0, 480.0, 300.0, 20.0));
        }
        if dialog {
            win = win.child(
                el(6, Role::Window, "Delete account?")
                    .at(160.0, 250.0, 300.0, 140.0)
                    .child(
                        el(7, Role::StaticText, "This cannot be undone.")
                            .at(170.0, 270.0, 250.0, 20.0),
                    )
                    .child(
                        el(30, Role::Button, "Delete")
                            .at(170.0, 340.0, 80.0, 28.0)
                            .can(&[Press]),
                    )
                    .child(
                        el(31, Role::Button, "Cancel")
                            .at(260.0, 340.0, 80.0, 28.0)
                            .can(&[Press]),
                    ),
            );
        }
        win
    }

    fn screen(tree: UiNode, fill: u8) -> FakeScreen {
        FakeScreen {
            tree,
            windows: vec![window(
                1,
                APP,
                "Juvo Fixture",
                Rect::new(100.0, 100.0, 480.0, 560.0),
            )],
            fill: [fill, fill, fill, 255],
        }
    }

    /// A FakePlatform showing the fixture, with its transitions wired up.
    pub fn platform() -> FakePlatform {
        let p = FakePlatform::new();
        p.add_screen("fixture", screen(base("", false), 240))
            .add_screen("fixture-saved", screen(base("Saved", false), 230))
            .add_screen("fixture-delete-dialog", screen(base("", true), 200))
            .add_screen(
                "fixture-deleted",
                screen(base("Account deleted", false), 220),
            );
        p.on(
            "fixture",
            Trigger::Element {
                element: SAVE,
                kind: Press,
            },
            "fixture-saved",
        )
        .on(
            "fixture",
            Trigger::Element {
                element: DELETE,
                kind: Press,
            },
            "fixture-delete-dialog",
        )
        .on(
            "fixture-delete-dialog",
            Trigger::Element {
                element: CANCEL,
                kind: Press,
            },
            "fixture",
        )
        .on(
            "fixture-delete-dialog",
            Trigger::Element {
                element: CONFIRM_DELETE,
                kind: Press,
            },
            "fixture-deleted",
        );
        p
    }
}
