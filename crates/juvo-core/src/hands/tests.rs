use super::*;
use crate::action::parse_action_line;
use crate::eyes::{ElementList, ListOptions};
use crate::guard::{Guard, GuardContext, Verdict};
use crate::mode::Mode;
use crate::platform::fake::{
    el, window, FakePlatform, FakeScreen, RecordedAction, Trigger, UiNodeExt,
};
use crate::platform::AccessibilityTree;
use crate::platform::{
    AppId, AppInfo, ElementActionKind, ElementHandle, Rect, Role, ScrollDirection,
};
use crate::settings::Safety;

use ElementActionKind::*;

const APP: &str = "app.juvo.fixture";

fn fake() -> FakePlatform {
    let tree = el(1, Role::Window, "Fixture")
        .at(0.0, 0.0, 800.0, 600.0)
        .child(
            el(2, Role::Button, "Save")
                .at(10.0, 10.0, 80.0, 24.0)
                .can(&[Press]),
        )
        .child(
            el(3, Role::TextField, "Name")
                .at(10.0, 40.0, 200.0, 24.0)
                .can(&[Focus, SetValue]),
        )
        .child(el(4, Role::Image, "Logo").at(300.0, 10.0, 50.0, 50.0))
        .child(
            el(5, Role::ScrollArea, "Results")
                .at(0.0, 100.0, 800.0, 400.0)
                .can(&[Scroll]),
        )
        .child(el(6, Role::TextField, "Plain").at(10.0, 70.0, 200.0, 24.0));
    let p = FakePlatform::new();
    p.add_screen(
        "main",
        FakeScreen {
            tree,
            windows: vec![window(1, APP, "Fixture", Rect::new(0.0, 0.0, 800.0, 600.0))],
            fill: [0, 0, 0, 255],
        },
    );
    p.add_screen(
        "saved",
        FakeScreen {
            tree: el(1, Role::Window, "Saved"),
            windows: vec![window(1, APP, "Saved", Rect::new(0.0, 0.0, 800.0, 600.0))],
            fill: [9, 9, 9, 255],
        },
    );
    p.add_app(AppInfo {
        id: AppId("com.example.calc".into()),
        name: "Calculator".into(),
        pid: 7,
    });
    p
}

/// Runs one action through guard (accepting any confirmation) and hands.
fn run(p: &FakePlatform, mode: Mode, line: &str) -> Result<Outcome, HandsError> {
    let tree = p
        .snapshot(&crate::platform::TreeScope::FocusedWindow)
        .unwrap();
    let list = ElementList::from_tree(&tree, &ListOptions::default());
    let mut ctx = GuardContext::new(mode, Safety::default());
    ctx.autopilot_allowed = true;
    ctx.target_app = Some(AppId(APP.into()));
    let action = parse_action_line(line).unwrap();
    let approval = match Guard::new().check(&action, &ctx, |id| list.get(id)) {
        Verdict::Allow(a) => a,
        Verdict::Confirm(c) => c.accept(),
        other => panic!("{line}: {other:?}"),
    };
    Hands::new(p, StopToken::new())
        .with_halo(Duration::ZERO)
        .with_os(Os::MacOs)
        .execute(&approval)
}

fn id_of(p: &FakePlatform, name: &str) -> u32 {
    let tree = p
        .snapshot(&crate::platform::TreeScope::FocusedWindow)
        .unwrap();
    let list = ElementList::from_tree(&tree, &ListOptions::default());
    list.elements.iter().find(|e| e.name == name).unwrap().id
}

#[test]
fn click_uses_accessibility_and_shows_halo() {
    let p = fake();
    p.on(
        "main",
        Trigger::Element {
            element: ElementHandle(2),
            kind: Press,
        },
        "saved",
    );
    let id = id_of(&p, "Save");
    let out = run(
        &p,
        Mode::Assist,
        &format!(r#"{{"act":"click","target":{{"id":{id}}}}}"#),
    )
    .unwrap();
    assert_eq!(out, Outcome::Acted(Via::Accessibility));
    assert_eq!(p.current_screen().as_deref(), Some("saved"));
    let actions = p.actions();
    assert!(
        matches!(&actions[0], RecordedAction::ShowOverlay(s) if matches!(s.items[0], OverlayItem::Halo { .. }))
    );
    assert!(matches!(
        actions[1],
        RecordedAction::Element {
            element: ElementHandle(2),
            ..
        }
    ));
    assert_eq!(actions[2], RecordedAction::ClearOverlay);
    assert!(actions.iter().all(|a| !a.is_raw_input()));
}

#[test]
fn type_uses_set_value() {
    let p = fake();
    let id = id_of(&p, "Name");
    let out = run(
        &p,
        Mode::Assist,
        &format!(r#"{{"act":"type","target":{{"id":{id}}},"text":"Priya"}}"#),
    )
    .unwrap();
    assert_eq!(out, Outcome::Acted(Via::Accessibility));
    let tree = p
        .snapshot(&crate::platform::TreeScope::FocusedWindow)
        .unwrap();
    assert_eq!(
        tree.walk()
            .find(|n| n.name == "Name")
            .unwrap()
            .value
            .as_deref(),
        Some("Priya")
    );
}

#[test]
fn raw_fallbacks_only_after_confirmation() {
    let p = fake();
    let logo = id_of(&p, "Logo");
    let out = run(
        &p,
        Mode::Assist,
        &format!(r#"{{"act":"click","target":{{"id":{logo}}}}}"#),
    )
    .unwrap();
    assert_eq!(out, Outcome::Acted(Via::RawInput));
    assert!(p
        .actions()
        .iter()
        .any(|a| matches!(a, RecordedAction::Click { at, .. } if *at == Point::new(325.0, 35.0))));

    let plain = id_of(&p, "Plain");
    run(
        &p,
        Mode::Assist,
        &format!(r#"{{"act":"type","target":{{"id":{plain}}},"text":"hi"}}"#),
    )
    .unwrap();
    assert!(p.actions().contains(&RecordedAction::TypeText("hi".into())));
}

#[test]
fn keys_follow_os_convention() {
    let p = fake();
    run(&p, Mode::Autopilot, r#"{"act":"key","keys":["ctrl","s"]}"#).unwrap();
    assert!(p
        .actions()
        .contains(&RecordedAction::KeyChord(vec![Key::Meta, Key::Char('s')])));
    assert_eq!(
        map_chord_for_os(&[Key::Ctrl, Key::Char('s')], Os::Windows),
        vec![Key::Ctrl, Key::Char('s')]
    );
    assert_eq!(
        map_chord_for_os(&[Key::Ctrl, Key::Shift, Key::Char('s')], Os::MacOs).len(),
        3
    );
}

#[test]
fn scroll_prefers_accessibility() {
    let p = fake();
    let id = id_of(&p, "Results");
    let out = run(
        &p,
        Mode::Assist,
        &format!(r#"{{"act":"scroll","target":{{"id":{id}}},"direction":"down","amount":2}}"#),
    )
    .unwrap();
    assert_eq!(out, Outcome::Acted(Via::Accessibility));
    let out = run(&p, Mode::Autopilot, r#"{"act":"scroll","direction":"up"}"#).unwrap();
    assert_eq!(out, Outcome::Acted(Via::RawInput));
    assert!(p.actions().iter().any(|a| matches!(a, RecordedAction::Scroll { direction: ScrollDirection::Up, at, .. } if *at == Point::new(720.0, 450.0))));
}

#[test]
fn open_say_done_wait() {
    let p = fake();
    assert_eq!(
        run(&p, Mode::Assist, r#"{"act":"open","app":"Calculator"}"#).unwrap(),
        Outcome::Acted(Via::AppControl)
    );
    assert_eq!(
        run(&p, Mode::Assist, r#"{"act":"say","text":"hi"}"#).unwrap(),
        Outcome::Said("hi".into())
    );
    assert_eq!(
        run(&p, Mode::Assist, r#"{"act":"done","summary":"ok"}"#).unwrap(),
        Outcome::Finished("ok".into())
    );
    assert_eq!(
        run(&p, Mode::Assist, r#"{"act":"wait","until":{"ms":1}}"#).unwrap(),
        Outcome::Acted(Via::Internal)
    );
    assert!(matches!(
        run(
            &p,
            Mode::Assist,
            r#"{"act":"wait","until":{"element":"Done"},"timeout_ms":100}"#
        )
        .unwrap(),
        Outcome::WaitForElement { .. }
    ));
}

#[test]
fn stop_interrupts_waits() {
    let p = fake();
    let ctx = GuardContext::new(Mode::Assist, Safety::default());
    let a = parse_action_line(r#"{"act":"wait","until":{"ms":20000}}"#).unwrap();
    let Verdict::Allow(approval) = Guard::new().check(&a, &ctx, |_| None) else {
        panic!()
    };
    let stop = StopToken::new();
    let s2 = stop.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        s2.stop();
    });
    let start = Instant::now();
    assert_eq!(
        Hands::new(&p, stop).execute(&approval),
        Err(HandsError::Stopped)
    );
    assert!(start.elapsed() < Duration::from_secs(1));
    t.join().unwrap();
}

#[test]
fn approval_is_bound_to_the_snapshot_it_was_granted_on() {
    // Later changes to the element list cannot alter an approval already given.
    let p = fake();
    let tree = p
        .snapshot(&crate::platform::TreeScope::FocusedWindow)
        .unwrap();
    let mut list = ElementList::from_tree(&tree, &ListOptions::default());
    let save = list.elements.iter().position(|e| e.name == "Save").unwrap();
    let ctx = GuardContext::new(Mode::Assist, Safety::default());
    let id = list.elements[save].id;
    let a = parse_action_line(&format!(r#"{{"act":"click","target":{{"id":{id}}}}}"#)).unwrap();
    let Verdict::Allow(approval) = Guard::new().check(&a, &ctx, |i| list.get(i)) else {
        panic!()
    };
    list.elements[save].actions.clear();
    let _ = list;
    let out = Hands::new(&p, StopToken::new())
        .with_halo(Duration::ZERO)
        .execute(&approval)
        .unwrap();
    assert_eq!(out, Outcome::Acted(Via::Accessibility));
    assert!(p.actions().iter().all(|a| !a.is_raw_input()));
}

fn approve_click(p: &FakePlatform, name: &str) -> crate::guard::Approval {
    let tree = p
        .snapshot(&crate::platform::TreeScope::FocusedWindow)
        .unwrap();
    let list = ElementList::from_tree(&tree, &ListOptions::default());
    let id = list.elements.iter().find(|e| e.name == name).unwrap().id;
    let ctx = GuardContext::new(Mode::Assist, Safety::default());
    let a = parse_action_line(&format!(r#"{{"act":"click","target":{{"id":{id}}}}}"#)).unwrap();
    match Guard::new().check(&a, &ctx, |i| list.get(i)) {
        Verdict::Allow(a) => a,
        other => panic!("{other:?}"),
    }
}

#[test]
fn stale_targets_are_refused() {
    let p = fake();
    let approval = approve_click(&p, "Save");
    p.set_screen("saved");
    let hands = Hands::new(&p, StopToken::new()).with_halo(Duration::ZERO);
    assert_eq!(hands.execute(&approval), Err(HandsError::StaleTarget));
    assert!(p.actions().is_empty(), "nothing may run on a stale target");
}

#[test]
fn renamed_or_disabled_targets_are_refused() {
    let p = fake();
    let approval = approve_click(&p, "Save");
    let renamed = el(1, Role::Window, "Fixture")
        .at(0.0, 0.0, 800.0, 600.0)
        .child(
            el(2, Role::Button, "Delete")
                .at(10.0, 10.0, 80.0, 24.0)
                .can(&[Press]),
        );
    p.add_screen(
        "renamed",
        FakeScreen {
            tree: renamed,
            windows: vec![window(1, APP, "F", Rect::new(0.0, 0.0, 800.0, 600.0))],
            fill: [0; 4],
        },
    );
    p.set_screen("renamed");
    let hands = Hands::new(&p, StopToken::new()).with_halo(Duration::ZERO);
    assert_eq!(hands.execute(&approval), Err(HandsError::StaleTarget));

    let disabled = el(1, Role::Window, "Fixture")
        .at(0.0, 0.0, 800.0, 600.0)
        .child(
            el(2, Role::Button, "Save")
                .at(10.0, 10.0, 80.0, 24.0)
                .can(&[Press])
                .disabled(),
        );
    p.add_screen(
        "disabled",
        FakeScreen {
            tree: disabled,
            windows: vec![window(1, APP, "F", Rect::new(0.0, 0.0, 800.0, 600.0))],
            fill: [0; 4],
        },
    );
    p.set_screen("disabled");
    assert_eq!(hands.execute(&approval), Err(HandsError::StaleTarget));
}

#[test]
fn moved_targets_are_followed() {
    let p = fake();
    let approval = approve_click(&p, "Save");
    let moved = el(1, Role::Window, "Fixture")
        .at(0.0, 0.0, 800.0, 600.0)
        .child(
            el(2, Role::Button, "Save")
                .at(400.0, 300.0, 80.0, 24.0)
                .can(&[Press]),
        );
    p.add_screen(
        "moved",
        FakeScreen {
            tree: moved,
            windows: vec![window(1, APP, "F", Rect::new(0.0, 0.0, 800.0, 600.0))],
            fill: [0; 4],
        },
    );
    p.set_screen("moved");
    Hands::new(&p, StopToken::new())
        .with_halo(Duration::ZERO)
        .execute(&approval)
        .unwrap();
    assert!(p
        .actions()
        .iter()
        .any(|a| matches!(a, RecordedAction::ShowOverlay(s)
        if s.items[0] == OverlayItem::Halo { rect: Rect::new(400.0, 300.0, 80.0, 24.0) })));
}

#[test]
fn targeted_input_never_touches_global_input() {
    let p = fake();
    let tree = p
        .snapshot(&crate::platform::TreeScope::FocusedWindow)
        .unwrap();
    let list = ElementList::from_tree(&tree, &ListOptions::default());
    let mut ctx = GuardContext::new(Mode::Assist, Safety::default());
    ctx.target_pid = Some(crate::platform::fake::FAKE_PID);
    let hands = Hands::new(&p, StopToken::new())
        .with_halo(Duration::ZERO)
        .with_os(Os::MacOs);
    let logo = list.elements.iter().find(|e| e.name == "Logo").unwrap().id;
    let plain = list.elements.iter().find(|e| e.name == "Plain").unwrap().id;
    for line in [
        format!(r#"{{"act":"click","target":{{"id":{logo}}}}}"#),
        format!(r#"{{"act":"type","target":{{"id":{plain}}},"text":"hi"}}"#),
        r#"{"act":"key","keys":["ctrl","f"]}"#.to_string(),
        r#"{"act":"scroll","direction":"down"}"#.to_string(),
    ] {
        let a = parse_action_line(&line).unwrap();
        let Verdict::Allow(approval) = Guard::new().check(&a, &ctx, |i| list.get(i)) else {
            panic!("{line}")
        };
        assert_eq!(
            hands.execute(&approval).unwrap(),
            Outcome::Acted(Via::TargetedInput),
            "{line}"
        );
    }
    let actions = p.actions();
    assert!(actions.iter().all(|a| !a.is_raw_input()), "{actions:?}");
    assert!(actions.contains(&RecordedAction::Targeted {
        pid: crate::platform::fake::FAKE_PID,
        input: Box::new(RecordedAction::KeyChord(vec![Key::Meta, Key::Char('f')]))
    }));
}
