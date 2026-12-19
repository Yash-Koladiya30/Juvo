use super::*;
use crate::platform::{ElementActionKind as K, ElementHandle, ElementStates, Rect};

fn element(id: u32, role: Role, actions: &[K]) -> NumberedElement {
    NumberedElement {
        id,
        handle: ElementHandle(id as u64),
        role: role.clone(),
        name: format!("el{id}"),
        value: None,
        bounds: Rect::new(0.0, 0.0, 10.0, 10.0),
        states: ElementStates {
            enabled: true,
            visible: true,
            secure: role == Role::SecureField,
            ..Default::default()
        },
        actions: actions.to_vec(),
        context: None,
    }
}

fn elements() -> Vec<NumberedElement> {
    vec![
        element(1, Role::Button, &[K::Press]),
        element(2, Role::TextField, &[K::Focus, K::SetValue]),
        element(3, Role::SecureField, &[K::Focus, K::SetValue]),
        element(4, Role::Image, &[]),
        element(5, Role::ScrollArea, &[K::Scroll]),
    ]
}

fn ctx(mode: Mode) -> GuardContext {
    let mut c = GuardContext::new(mode, Safety::default());
    c.target_app = Some(AppId("app.mail".into()));
    c
}

fn check(action: &str, c: &GuardContext) -> Verdict {
    let els = elements();
    let a = crate::action::parse_action_line(action).unwrap();
    Guard::new().check(&a, c, |id| els.iter().find(|e| e.id == id))
}

const CLICK_1: &str = r#"{"act":"click","target":{"id":1}}"#;

#[test]
fn assist_allows_accessible_click() {
    let Verdict::Allow(a) = check(CLICK_1, &ctx(Mode::Assist)) else {
        panic!()
    };
    assert_eq!(a.target().unwrap().id, 1);
    assert!(!a.raw_input_allowed());
    assert!(!a.is_expired());
}

#[test]
fn stop_and_pause_win_over_everything() {
    let mut c = ctx(Mode::Autopilot);
    c.run_state = RunState::Stopped;
    assert_eq!(
        check(r#"{"act":"say","text":"hi"}"#, &c),
        Verdict::Deny(DenyReason::Stopped)
    );
    c.run_state = RunState::Paused;
    assert_eq!(check(CLICK_1, &c), Verdict::Deny(DenyReason::Paused));
}

#[test]
fn preview_and_teach_only_show() {
    for mode in [Mode::Preview, Mode::Teach] {
        let Verdict::ShowOnly { target } = check(CLICK_1, &ctx(mode)) else {
            panic!("{mode:?}")
        };
        assert_eq!(target.unwrap().id, 1);
        assert!(matches!(
            check(r#"{"act":"type","target":{"id":2},"text":"x"}"#, &ctx(mode)),
            Verdict::ShowOnly { .. }
        ));
        assert!(matches!(
            check(r#"{"act":"wait","until":{"ms":10}}"#, &ctx(mode)),
            Verdict::Allow(_)
        ));
        assert!(matches!(
            check(r#"{"act":"done","summary":"ok"}"#, &ctx(mode)),
            Verdict::Allow(_)
        ));
    }
}

#[test]
fn unknown_element_is_denied() {
    assert_eq!(
        check(r#"{"act":"click","target":{"id":42}}"#, &ctx(Mode::Assist)),
        Verdict::Deny(DenyReason::UnknownElement(42))
    );
}

#[test]
fn coordinates_need_allowed_autopilot() {
    let click_xy = r#"{"act":"click","target":{"x":5,"y":5}}"#;
    assert_eq!(
        check(click_xy, &ctx(Mode::Assist)),
        Verdict::Deny(DenyReason::CoordinatesNeedAutopilot)
    );
    let not_allowed = ctx(Mode::Autopilot);
    assert_eq!(
        check(click_xy, &not_allowed),
        Verdict::Deny(DenyReason::CoordinatesNeedAutopilot)
    );
    let mut allowed = ctx(Mode::Autopilot);
    allowed.autopilot_allowed = true;
    let Verdict::Allow(a) = check(click_xy, &allowed) else {
        panic!()
    };
    assert!(a.raw_input_allowed());
}

#[test]
fn assist_asks_before_raw_input() {
    let c = ctx(Mode::Assist);
    for line in [
        r#"{"act":"key","keys":["ctrl","s"]}"#,
        r#"{"act":"click","target":{"id":4}}"#,
        r#"{"act":"type","text":"hello"}"#,
        r#"{"act":"scroll","direction":"down"}"#,
    ] {
        let Verdict::Confirm(p) = check(line, &c) else {
            panic!("{line}")
        };
        assert_eq!(p.reason, ConfirmReason::NeedsRawInput);
        assert!(p.accept().raw_input_allowed());
    }
    assert!(matches!(
        check(r#"{"act":"type","target":{"id":2},"text":"hi"}"#, &c),
        Verdict::Allow(_)
    ));
    assert!(matches!(
        check(
            r#"{"act":"scroll","target":{"id":5},"direction":"down"}"#,
            &c
        ),
        Verdict::Allow(_)
    ));
}

#[test]
fn typing_into_secure_field_always_confirms() {
    let mut auto = ctx(Mode::Autopilot);
    auto.autopilot_allowed = true;
    for c in [ctx(Mode::Assist), auto] {
        let Verdict::Confirm(p) = check(r#"{"act":"type","target":{"id":3},"text":"pw"}"#, &c)
        else {
            panic!()
        };
        assert_eq!(p.reason, ConfirmReason::Credentials);
        let approval = p.accept();
        assert_eq!(approval.target().unwrap().id, 3);
    }
}

#[test]
fn private_window_scope() {
    let mut c = ctx(Mode::Assist);
    c.private_app = Some(AppId("app.mail".into()));
    assert!(matches!(check(CLICK_1, &c), Verdict::Allow(_)));
    c.target_app = Some(AppId("app.browser".into()));
    assert_eq!(
        check(CLICK_1, &c),
        Verdict::Deny(DenyReason::OutsidePrivateWindow)
    );
    c.target_app = None;
    assert_eq!(
        check(CLICK_1, &c),
        Verdict::Deny(DenyReason::OutsidePrivateWindow)
    );
    c.target_app = Some(AppId("app.mail".into()));
    assert_eq!(
        check(r#"{"act":"open","app":"Terminal"}"#, &c),
        Verdict::Deny(DenyReason::OutsidePrivateWindow)
    );
    assert_eq!(
        check(r#"{"act":"quit","app":"Terminal"}"#, &c),
        Verdict::Deny(DenyReason::OutsidePrivateWindow)
    );
}

#[test]
fn elevated_windows_are_off_limits() {
    let mut c = ctx(Mode::Assist);
    c.target_elevated = true;
    assert_eq!(
        check(CLICK_1, &c),
        Verdict::Deny(DenyReason::ElevatedWindow)
    );
    assert!(matches!(
        check(r#"{"act":"wait","until":{"ms":1}}"#, &c),
        Verdict::Allow(_)
    ));
}

#[test]
fn limits() {
    let mut c = ctx(Mode::Assist);
    c.steps_taken = c.limits.max_steps;
    assert_eq!(check(CLICK_1, &c), Verdict::Deny(DenyReason::StepLimit));
    let mut c = ctx(Mode::Assist);
    c.limits.task_timeout_secs = 10;
    c.task_started = Instant::now() - Duration::from_secs(11);
    assert_eq!(check(CLICK_1, &c), Verdict::Deny(DenyReason::TimeLimit));
    // Saying "done" still works at the limit so the task can end cleanly.
    assert!(matches!(
        check(r#"{"act":"done","summary":"stopped"}"#, &c),
        Verdict::Allow(_)
    ));
}

#[test]
fn approval_carries_exact_action() {
    let Verdict::Allow(a) = check(CLICK_1, &ctx(Mode::Assist)) else {
        panic!()
    };
    assert_eq!(
        a.action(),
        &crate::action::parse_action_line(CLICK_1).unwrap()
    );
}

#[test]
fn rule_denials_and_sensitive_confirms_flow_through() {
    let c = ctx(Mode::Assist);
    assert!(matches!(
        check(r#"{"act":"type","target":{"id":2},"text":"rm -rf /"}"#, &c),
        Verdict::Deny(DenyReason::Rule(_))
    ));
    // Sensitive chord in Assist: one confirmation covers raw input too.
    let Verdict::Confirm(p) = check(r#"{"act":"key","keys":["cmd","q"]}"#, &c) else {
        panic!()
    };
    assert!(matches!(p.reason, ConfirmReason::Sensitive(_)));
    assert!(p.accept().raw_input_allowed());
    // Autopilot still asks for sensitive things.
    let mut auto = ctx(Mode::Autopilot);
    auto.autopilot_allowed = true;
    assert!(matches!(
        check(r#"{"act":"key","keys":["alt","f4"]}"#, &auto),
        Verdict::Confirm(_)
    ));
}

#[test]
fn third_identical_change_is_denied() {
    let mut c = ctx(Mode::Assist);
    let click = crate::action::parse_action_line(CLICK_1).unwrap();
    c.recent = vec![click.clone()];
    assert!(matches!(check(CLICK_1, &c), Verdict::Allow(_)));
    c.recent = vec![click.clone(), click.clone()];
    assert_eq!(check(CLICK_1, &c), Verdict::Deny(DenyReason::Repeated));
    // On a new screen number 1 is another element, so counting starts over.
    c.before_this_screen = 1;
    assert!(matches!(check(CLICK_1, &c), Verdict::Allow(_)));
    c.recent.push(click.clone());
    assert_eq!(check(CLICK_1, &c), Verdict::Deny(DenyReason::Repeated));
    c.before_this_screen = 99;
    assert!(matches!(check(CLICK_1, &c), Verdict::Allow(_)));
    c.before_this_screen = 0;
    // Scrolling repeatedly is normal.
    let scroll = r#"{"act":"scroll","target":{"id":5},"direction":"down"}"#;
    let s = crate::action::parse_action_line(scroll).unwrap();
    c.recent = vec![s.clone(), s];
    assert!(matches!(check(scroll, &c), Verdict::Allow(_)));
}

#[test]
fn assist_uses_targeted_input_without_asking_when_pid_known() {
    let mut c = ctx(Mode::Assist);
    c.target_pid = Some(77);
    let Verdict::Allow(a) = check(r#"{"act":"click","target":{"id":4}}"#, &c) else {
        panic!()
    };
    assert_eq!(a.targeted_pid(), Some(77));
    assert!(!a.raw_input_allowed());
    // Accessible actions don't need it.
    let Verdict::Allow(a) = check(CLICK_1, &c) else {
        panic!()
    };
    assert_eq!(a.targeted_pid(), None);
    // Sensitive chords still ask, and the approval keeps the targeted route.
    let Verdict::Confirm(p) = check(r#"{"act":"key","keys":["cmd","w"]}"#, &c) else {
        panic!()
    };
    let a = p.accept();
    assert_eq!(a.targeted_pid(), Some(77));
    assert!(!a.raw_input_allowed());
}

#[test]
fn system_commands_respect_mode_and_state() {
    use crate::platform::SystemCommand;
    let g = Guard::new();
    assert_eq!(
        g.check_system(SystemCommand::Mute, &ctx(Mode::Assist))
            .unwrap()
            .command(),
        SystemCommand::Mute
    );
    assert_eq!(
        g.check_system(SystemCommand::Mute, &ctx(Mode::Preview)),
        Err(DenyReason::ModeForbids(Mode::Preview))
    );
    let mut c = ctx(Mode::Assist);
    c.run_state = RunState::Stopped;
    assert_eq!(
        g.check_system(SystemCommand::LockScreen, &c),
        Err(DenyReason::Stopped)
    );
}

#[test]
fn a_yes_in_autopilot_keeps_raw_input() {
    // Closing a tab asks first; once accepted it must still be pressable.
    let mut c = ctx(Mode::Autopilot);
    c.autopilot_allowed = true;
    let Verdict::Confirm(p) = check(r#"{"act":"key","keys":["ctrl","w"]}"#, &c) else {
        panic!("closing asks first")
    };
    assert!(p.accept().raw_input_allowed());
}
