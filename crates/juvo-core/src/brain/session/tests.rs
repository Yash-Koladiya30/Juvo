use super::*;
use crate::audit::AuditFilter;
use crate::brain::model::ScriptedModel;
use crate::mode::Mode;
use crate::platform::fake::{fixture, FakePlatform};
use crate::platform::{AccessibilityTree, AppId, UserInputKind};
use crate::settings::Safety;
use crate::stop::StopToken;
use std::cell::RefCell;

struct Answer(bool, RefCell<usize>);
impl Confirmer for Answer {
    fn confirm(&self, _: &PendingConfirmation, countdown: Duration) -> bool {
        assert_eq!(countdown, Duration::from_secs(10));
        *self.1.borrow_mut() += 1;
        self.0
    }
}

fn ids(p: &FakePlatform) -> ElementList {
    ElementList::from_tree(
        &p.snapshot(&TreeScope::FocusedWindow).unwrap(),
        &ListOptions::default(),
    )
}

fn id(p: &FakePlatform, name: &str) -> u32 {
    ids(p).elements.iter().find(|e| e.name == name).unwrap().id
}

fn ctx(mode: Mode) -> GuardContext {
    let mut c = GuardContext::new(mode, Safety::default());
    c.target_app = Some(AppId(fixture::APP.into()));
    c
}

fn session<'a>(
    p: &'a FakePlatform,
    m: &'a ScriptedModel,
    c: &'a Answer,
    audit: Option<&'a AuditLog>,
    stop: Arc<StopSwitch>,
) -> Session<'a> {
    Session {
        platform: p,
        model: m,
        stop,
        confirmer: c,
        audit,
        scope: TreeScope::FocusedWindow,
        halo: Duration::ZERO,
        use_grammar: true,
        settle: Duration::from_millis(150),
        decider: None,
    }
}

fn switch() -> Arc<StopSwitch> {
    Arc::new(StopSwitch::new(
        StopToken::new(),
        Duration::from_millis(600),
    ))
}

#[test]
fn executes_each_action_as_it_streams_and_finishes() {
    let p = fixture::platform();
    let (name, save) = (id(&p, "Name"), id(&p, "Save"));
    let m = ScriptedModel::new([format!(
        "{{\"act\":\"type\",\"target\":{{\"id\":{name}}},\"text\":\"Priya\",\"why\":\"enter name\"}}\n{{\"act\":\"click\",\"target\":{{\"id\":{save}}}}}\n{{\"act\":\"done\",\"summary\":\"Saved Priya.\"}}\n"
    )]);
    let dir = tempfile::tempdir().unwrap();
    let log = AuditLog::new(dir.path());
    let c = Answer(false, RefCell::new(0));
    let s = session(&p, &m, &c, Some(&log), switch());
    let mut evs = Vec::new();
    let mut gctx = ctx(Mode::Assist);
    let r = s.run_turn(PlanInput::new("save Priya", ""), &mut gctx, &mut |e| {
        evs.push(e)
    });
    assert_eq!(r, TurnResult::Done("Saved Priya.".into()));
    assert_eq!(p.current_screen().as_deref(), Some("fixture-saved"));
    assert_eq!(gctx.steps_taken, 3);
    assert!(
        matches!(&evs[0], SessionEvent::Step { why: Some(w), target: Some(t) } if w == "enter name" && t == "Name")
    );
    assert_eq!(log.read(&AuditFilter::default()).unwrap().len(), 3);
    // The planner saw the element list.
    assert!(m.requests.lock().unwrap()[0]
        .prompt
        .contains("textfield \"Name\""));
}

#[test]
fn cancelled_confirmation_ends_turn_without_acting() {
    let p = fixture::platform();
    let del = id(&p, "Delete account");
    let m = ScriptedModel::new([format!("{{\"act\":\"click\",\"target\":{{\"id\":{del}}}}}\n{{\"act\":\"done\",\"summary\":\"x\"}}\n")]);
    let c = Answer(false, RefCell::new(0));
    let s = session(&p, &m, &c, None, switch());
    let r = s.run_turn(
        PlanInput::new("delete my account", ""),
        &mut ctx(Mode::Assist),
        &mut |_| {},
    );
    assert!(matches!(r, TurnResult::NeedsReplan(_)));
    assert_eq!(*c.1.borrow(), 1);
    assert_eq!(p.current_screen().as_deref(), Some("fixture"));
}

#[test]
fn accepted_confirmation_proceeds() {
    let p = fixture::platform();
    let del = id(&p, "Delete account");
    let m = ScriptedModel::new([format!(
        "{{\"act\":\"click\",\"target\":{{\"id\":{del}}}}}\n"
    )]);
    let c = Answer(true, RefCell::new(0));
    let s = session(&p, &m, &c, None, switch());
    let r = s.run_turn(
        PlanInput::new("delete", ""),
        &mut ctx(Mode::Assist),
        &mut |_| {},
    );
    assert_eq!(p.current_screen().as_deref(), Some("fixture-delete-dialog"));
    assert!(
        matches!(r, TurnResult::NeedsReplan(_)),
        "no done yet: look again"
    );
}

#[test]
fn stop_during_turn_ends_it() {
    let p = fixture::platform();
    let stop = switch();
    stop.install(&p).unwrap();
    let name = id(&p, "Name");
    let m = ScriptedModel::new([format!(
        "{{\"act\":\"type\",\"target\":{{\"id\":{name}}},\"text\":\"a\"}}\n{{\"act\":\"type\",\"target\":{{\"id\":{name}}},\"text\":\"b\"}}\n"
    )]);
    p.simulate_user_input(UserInputKind::Escape);
    p.simulate_user_input(UserInputKind::Escape);
    let c = Answer(true, RefCell::new(0));
    let s = session(&p, &m, &c, None, stop);
    let r = s.run_turn(PlanInput::new("x", ""), &mut ctx(Mode::Assist), &mut |_| {});
    assert_eq!(r, TurnResult::Stopped);
    assert!(p
        .actions()
        .iter()
        .all(|a| !matches!(a, crate::platform::fake::RecordedAction::Element { .. })));
}

#[test]
fn preview_highlights_only() {
    let p = fixture::platform();
    let save = id(&p, "Save");
    let m = ScriptedModel::new([format!("{{\"act\":\"click\",\"target\":{{\"id\":{save}}}}}\n{{\"act\":\"done\",\"summary\":\"shown\"}}\n")]);
    let c = Answer(true, RefCell::new(0));
    let s = session(&p, &m, &c, None, switch());
    let mut evs = Vec::new();
    let r = s.run_turn(PlanInput::new("x", ""), &mut ctx(Mode::Preview), &mut |e| {
        evs.push(e)
    });
    assert_eq!(r, TurnResult::Done("shown".into()));
    assert!(evs.contains(&SessionEvent::Highlighted {
        target: "Save".into()
    }));
    assert_eq!(p.current_screen().as_deref(), Some("fixture"));
}

#[test]
fn wait_for_element_appears_or_times_out() {
    let p = fixture::platform();
    let save = id(&p, "Save");
    let m = ScriptedModel::new([format!(
        "{{\"act\":\"click\",\"target\":{{\"id\":{save}}}}}\n{{\"act\":\"wait\",\"until\":{{\"element\":\"Saved\"}},\"timeout_ms\":500}}\n{{\"act\":\"wait\",\"until\":{{\"element\":\"Never\"}},\"timeout_ms\":200}}\n"
    )]);
    let c = Answer(true, RefCell::new(0));
    let s = session(&p, &m, &c, None, switch());
    let r = s.run_turn(PlanInput::new("x", ""), &mut ctx(Mode::Assist), &mut |_| {});
    assert_eq!(
        r,
        TurnResult::NeedsReplan("\"Never\" did not appear".into())
    );
}

#[test]
fn invalid_planner_output_requests_replan() {
    let p = fixture::platform();
    let m = ScriptedModel::new(["garbage\n", "more garbage\n"]);
    let c = Answer(true, RefCell::new(0));
    let s = session(&p, &m, &c, None, switch());
    let r = s.run_turn(PlanInput::new("x", ""), &mut ctx(Mode::Assist), &mut |_| {});
    assert!(matches!(r, TurnResult::NeedsReplan(m) if m.contains("invalid")));
}

#[test]
fn instant_intents_run_without_the_planner() {
    use crate::brain::instant::recognize;
    use crate::platform::fake::RecordedAction;
    use crate::platform::SystemCommand;
    let p = fixture::platform();
    let m = ScriptedModel::new(Vec::<String>::new());
    let c = Answer(true, RefCell::new(0));
    let s = session(&p, &m, &c, None, switch());
    let mut gctx = ctx(Mode::Autopilot);
    gctx.autopilot_allowed = true;
    assert_eq!(
        s.run_instant(recognize("mute").unwrap(), &mut gctx, &mut |_| {}),
        Some(TurnResult::Done("Mute".into()))
    );
    assert!(p
        .actions()
        .contains(&RecordedAction::System(SystemCommand::Mute)));
    assert!(matches!(
        s.run_instant(recognize("scroll down").unwrap(), &mut gctx, &mut |_| {}),
        Some(TurnResult::Done(_))
    ));
    assert!(matches!(
        s.run_instant(recognize("a bit more").unwrap(), &mut gctx, &mut |_| {}),
        Some(TurnResult::Done(_))
    ));
    let scrolls = p
        .actions()
        .iter()
        .filter(|a| matches!(a, RecordedAction::Scroll { .. }))
        .count();
    assert_eq!(scrolls, 2);
    let mut evs = Vec::new();
    s.run_instant(recognize("teach me").unwrap(), &mut gctx, &mut |e| {
        evs.push(e)
    });
    assert_eq!(gctx.mode, Mode::Teach);
    assert_eq!(evs, vec![SessionEvent::ModeChanged(Mode::Teach)]);
    // System commands never run in Teach.
    assert!(matches!(
        s.run_instant(recognize("mute").unwrap(), &mut gctx, &mut |_| {}),
        Some(TurnResult::NeedsReplan(_))
    ));
    assert!(m.requests.lock().unwrap().is_empty(), "no model calls");
}

#[test]
fn again_without_history_falls_back() {
    use crate::brain::instant::recognize;
    let p = fixture::platform();
    let m = ScriptedModel::new(Vec::<String>::new());
    let c = Answer(true, RefCell::new(0));
    let s = session(&p, &m, &c, None, switch());
    assert_eq!(
        s.run_instant(
            recognize("again").unwrap(),
            &mut ctx(Mode::Assist),
            &mut |_| {}
        ),
        None
    );
}

#[test]
fn spoken_stop_stops() {
    use crate::brain::instant::recognize;
    let p = fixture::platform();
    let m = ScriptedModel::new(Vec::<String>::new());
    let c = Answer(true, RefCell::new(0));
    let stop = switch();
    let s = session(&p, &m, &c, None, stop.clone());
    assert_eq!(
        s.run_instant(
            recognize("Juvo, stop").unwrap(),
            &mut ctx(Mode::Assist),
            &mut |_| {}
        ),
        Some(TurnResult::Stopped)
    );
    assert_eq!(stop.run_state(), RunState::Stopped);
}

#[test]
fn no_visible_change_requests_replan() {
    // Pressing "Remember me" changes nothing on the scripted screen.
    let p = fixture::platform();
    let remember = id(&p, "Remember me");
    let m = ScriptedModel::new([format!("{{\"act\":\"click\",\"target\":{{\"id\":{remember}}}}}\n{{\"act\":\"done\",\"summary\":\"x\"}}\n")]);
    let c = Answer(true, RefCell::new(0));
    let s = session(&p, &m, &c, None, switch());
    let r = s.run_turn(PlanInput::new("x", ""), &mut ctx(Mode::Assist), &mut |_| {});
    assert_eq!(
        r,
        TurnResult::NeedsReplan("no visible change after clicking".into())
    );
}

#[test]
fn decider_can_add_confirmations_and_reject_false_done() {
    use crate::brain::decide::{Decider, Question};
    struct Paranoid;
    impl Decider for Paranoid {
        fn decide(&self, q: &Question) -> bool {
            match q {
                Question::Risky { .. } => true,
                Question::StepDone { .. } => false,
                _ => false,
            }
        }
    }
    let p = fixture::platform();
    let name = id(&p, "Name");
    let m = ScriptedModel::new([format!("{{\"act\":\"type\",\"target\":{{\"id\":{name}}},\"text\":\"a\"}}\n{{\"act\":\"done\",\"summary\":\"ok\"}}\n")]);
    let c = Answer(true, RefCell::new(0));
    let mut s = session(&p, &m, &c, None, switch());
    s.decider = Some(&Paranoid);
    let r = s.run_turn(PlanInput::new("x", ""), &mut ctx(Mode::Assist), &mut |_| {});
    assert_eq!(*c.1.borrow(), 1, "the ordinary typing step now asked first");
    assert_eq!(
        r,
        TurnResult::NeedsReplan("the screen does not show the task is finished".into())
    );
}
