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
    fn confirm(&self, _: &PendingConfirmation) -> bool {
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
        teach_wait: Duration::from_millis(600),
        notes: &[],
        recent: &[],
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
    assert_eq!(r, TurnResult::LookAgain, "no done yet");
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
        TurnResult::NeedsReplan("\"Never\" did not appear; go by what is on screen now".into())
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

fn timings(evs: &[SessionEvent]) -> Vec<ActionTiming> {
    evs.iter()
        .filter_map(|e| match e {
            SessionEvent::Timing(t) => Some(t.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn every_action_carried_out_is_timed() {
    let p = fixture::platform();
    let (name, save) = (id(&p, "Name"), id(&p, "Save"));
    let m = ScriptedModel::new([format!(
        "{{\"act\":\"type\",\"target\":{{\"id\":{name}}},\"text\":\"Priya\"}}\n{{\"act\":\"click\",\"target\":{{\"id\":{save}}}}}\n{{\"act\":\"wait\",\"until\":{{\"element\":\"Saved\"}},\"timeout_ms\":500}}\n{{\"act\":\"done\",\"summary\":\"ok\"}}\n"
    )]);
    let c = Answer(true, RefCell::new(0));
    let mut s = session(&p, &m, &c, None, switch());
    s.halo = Duration::from_millis(40);
    let mut evs = Vec::new();
    s.run_turn(PlanInput::new("x", ""), &mut ctx(Mode::Assist), &mut |e| {
        evs.push(e)
    });
    let ts = timings(&evs);
    let kinds: Vec<_> = ts.iter().map(|t| (t.kind.as_str(), t.step)).collect();
    assert_eq!(kinds, [("type", 0), ("click", 1), ("wait", 2), ("done", 3)]);
    // The halo pause is part of carrying an action out...
    assert!(ts[0].execute_ms >= 40.0 && ts[1].execute_ms >= 40.0);
    // ...but must not be charged to the planning time of later actions.
    assert!(ts[3].line_ms < 40.0, "{:?}", ts[3]);
    assert!(ts.iter().all(|t| t.observe_ms == ts[0].observe_ms));
}

#[test]
fn waiting_for_the_user_is_not_timed_as_checking() {
    struct Slow;
    impl Confirmer for Slow {
        fn confirm(&self, _: &PendingConfirmation) -> bool {
            std::thread::sleep(Duration::from_millis(80));
            true
        }
    }
    let p = fixture::platform();
    let del = id(&p, "Delete account");
    let m = ScriptedModel::new([format!(
        "{{\"act\":\"click\",\"target\":{{\"id\":{del}}}}}\n"
    )]);
    let c = Answer(true, RefCell::new(0));
    let mut s = session(&p, &m, &c, None, switch());
    s.confirmer = &Slow;
    let mut evs = Vec::new();
    s.run_turn(PlanInput::new("x", ""), &mut ctx(Mode::Assist), &mut |e| {
        evs.push(e)
    });
    let ts = timings(&evs);
    assert_eq!(ts.len(), 1);
    assert!(ts[0].to_action_ms() < 80.0, "{:?}", ts[0]);
}

#[test]
fn ineffective_actions_are_timed_and_refused_ones_are_not() {
    let p = fixture::platform();
    let (remember, del) = (id(&p, "Remember me"), id(&p, "Delete account"));
    let c = Answer(false, RefCell::new(0));
    let run = |target: u32| {
        let m = ScriptedModel::new([format!(
            "{{\"act\":\"click\",\"target\":{{\"id\":{target}}}}}\n"
        )]);
        let s = session(&p, &m, &c, None, switch());
        let mut evs = Vec::new();
        s.run_turn(PlanInput::new("x", ""), &mut ctx(Mode::Assist), &mut |e| {
            evs.push(e)
        });
        timings(&evs)
    };
    let no_effect = run(remember);
    assert_eq!(no_effect.len(), 1);
    // The whole settle time was spent watching for a change.
    assert!(no_effect[0].effect_ms >= 150.0, "{no_effect:?}");
    assert!(run(del).is_empty(), "cancelled on the confirm card");
}

#[test]
fn instant_intents_are_timed_without_reading_the_screen() {
    use crate::brain::instant::recognize;
    use crate::platform::fake::FakeOp;
    use crate::platform::PlatformError;
    let p = fixture::platform();
    let m = ScriptedModel::new(Vec::<String>::new());
    let c = Answer(true, RefCell::new(0));
    let s = session(&p, &m, &c, None, switch());
    let mut gctx = ctx(Mode::Autopilot);
    gctx.autopilot_allowed = true;
    // Armed failure: still pending afterwards only if nothing took a snapshot.
    p.fail_next(FakeOp::Snapshot, PlatformError::Timeout);
    let mut evs = Vec::new();
    for words in ["scroll down", "mute"] {
        s.run_instant(recognize(words).unwrap(), &mut gctx, &mut |e| evs.push(e));
    }
    assert_eq!(
        p.snapshot(&TreeScope::FocusedWindow),
        Err(PlatformError::Timeout),
        "instant intents must not read the screen"
    );
    let ts = timings(&evs);
    assert_eq!(ts.len(), 2);
    assert!(ts.iter().all(|t| t.kind == "instant" && t.line_ms == 0.0));
    // SPEC §9: under 50 ms from transcript to dispatch.
    assert!(ts.iter().all(|t| t.to_action_ms() < 50.0), "{ts:?}");
}

fn turn(p: &FakePlatform, mode: Mode, script: String) -> (TurnResult, Vec<SessionEvent>) {
    let m = ScriptedModel::new([script]);
    let c = Answer(true, RefCell::new(0));
    let s = session(p, &m, &c, None, switch());
    let mut evs = Vec::new();
    let r = s.run_turn(PlanInput::new("x", ""), &mut ctx(mode), &mut |e| {
        evs.push(e)
    });
    (r, evs)
}

fn click(id: u32) -> String {
    format!("{{\"act\":\"click\",\"target\":{{\"id\":{id}}}}}\n")
}

const DONE: &str = "{\"act\":\"done\",\"summary\":\"ok\"}\n";

#[test]
fn done_is_not_trusted_on_a_screen_the_planner_has_not_seen() {
    // "Delete account" opens a dialog, so "done" was said blind.
    let p = fixture::platform();
    let del = id(&p, "Delete account");
    let (r, evs) = turn(&p, Mode::Assist, click(del) + DONE);
    assert_eq!(r, TurnResult::Unconfirmed("ok".into()));
    assert!(!evs.iter().any(|e| matches!(e, SessionEvent::Finished(_))));
    // "Save" only changes a status text: same place, so done counts.
    let p = fixture::platform();
    let save = id(&p, "Save");
    let (r, _) = turn(&p, Mode::Assist, click(save) + DONE);
    assert_eq!(r, TurnResult::Done("ok".into()));
}

#[test]
fn planning_past_a_new_screen_looks_again_instead_of_failing() {
    let p = fixture::platform();
    let del = id(&p, "Delete account");
    let (r, evs) = turn(&p, Mode::Assist, click(del) + &click(99));
    assert_eq!(r, TurnResult::LookAgain);
    assert!(!evs.iter().any(|e| matches!(e, SessionEvent::Denied { .. })));
    // As a first step, an unknown number is a planning mistake.
    let (r, _) = turn(&fixture::platform(), Mode::Assist, click(99));
    assert_eq!(
        r,
        TurnResult::NeedsReplan("there is no element 99 on screen".into())
    );
}

#[test]
fn completed_steps_are_described_without_typed_text() {
    let p = fixture::platform();
    let (name, save) = (id(&p, "Name"), id(&p, "Save"));
    let (_, evs) = turn(
        &p,
        Mode::Assist,
        format!("{{\"act\":\"type\",\"target\":{{\"id\":{name}}},\"text\":\"Priya\"}}\n")
            + &click(save)
            + DONE,
    );
    let steps: Vec<_> = evs
        .iter()
        .filter_map(|e| match e {
            SessionEvent::Completed(s) => Some(s.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        steps,
        [
            "Typed the text into textfield \"Name\" in \"Profile\"",
            "Clicked button \"Save\" in \"Profile\""
        ]
    );
}

#[test]
fn a_turn_that_only_talks_or_only_shows_ends_the_task() {
    let p = fixture::platform();
    let say = "{\"act\":\"say\",\"text\":\"Which account?\"}\n";
    let (r, _) = turn(&p, Mode::Assist, say.into());
    assert_eq!(r, TurnResult::Done("Which account?".into()));
    let save = id(&p, "Save");
    let (r, _) = turn(&p, Mode::Preview, click(save));
    assert_eq!(r, TurnResult::Done("showed the steps".into()));
    // Talking after acting still leaves a screen to check.
    let (r, _) = turn(&p, Mode::Assist, click(save) + say);
    assert_eq!(r, TurnResult::LookAgain);
}

#[test]
fn instant_commands_say_what_they_did() {
    use crate::brain::instant::{recognize, InstantIntent};
    let said = |request: &str| match recognize(request) {
        Some(InstantIntent::Actions(a)) => super::instant_summary(&a),
        _ => panic!("{request} is not an instant command"),
    };
    assert_eq!(said("open the calculator"), "Opened Calculator.");
    assert_eq!(said("scroll down"), "Scrolled down.");
    assert_eq!(said("copy"), "Pressed ctrl+c.");
    let typed = said("type my secret plan");
    assert!(!typed.contains("secret"), "typed text is not repeated");
}

#[test]
fn preview_says_nothing_was_done() {
    use crate::brain::instant::recognize;
    let p = fixture::platform();
    let m = ScriptedModel::new(Vec::<String>::new());
    let c = Answer(true, RefCell::new(0));
    let s = session(&p, &m, &c, None, switch());
    let mut gctx = ctx(Mode::Preview);
    assert_eq!(
        s.run_instant(recognize("scroll down").unwrap(), &mut gctx, &mut |_| {}),
        Some(TurnResult::Done(
            "Would scroll down. Nothing was done in Preview mode.".into()
        ))
    );
    assert!(p.actions().is_empty(), "nothing was done");
}

#[test]
fn what_the_user_said_runs_without_asking_but_a_skill_step_asks() {
    use crate::brain::instant::recognize;
    use crate::platform::fake::RecordedAction;
    use crate::skills::SkillStep;
    let p = fixture::platform();
    let m = ScriptedModel::new(Vec::<String>::new());
    let c = Answer(false, RefCell::new(0));
    let s = session(&p, &m, &c, None, switch());
    let mut gctx = ctx(Mode::Autopilot);
    gctx.autopilot_allowed = true;
    let closes = |p: &FakePlatform| {
        p.actions()
            .iter()
            .filter(|a| matches!(a, RecordedAction::KeyChord(_)))
            .count()
    };

    // "close tab": the user named it, so no card.
    let mut seen = Vec::new();
    let r = s.run_instant(recognize("close tab").unwrap(), &mut gctx, &mut |e| {
        seen.push(format!("{e:?}"))
    });
    assert!(matches!(r, Some(TurnResult::Done(_))), "{r:?} {seen:?}");
    assert_eq!(*c.1.borrow(), 0, "no card for what the user said");
    assert_eq!(closes(&p), 1);

    // The same step inside a saved skill was not said by the user: it asks,
    // and with no yes nothing happens.
    let step = SkillStep {
        action: Action::Key {
            keys: vec!["ctrl".into(), "w".into()],
            why: None,
        },
        target: None,
    };
    let r = s.run_skill(&[step], &mut gctx, &mut |_| {});
    assert!(matches!(r, TurnResult::NeedsReplan(_)), "{r:?}");
    assert_eq!(*c.1.borrow(), 1, "the skill step asked");
    assert_eq!(closes(&p), 1, "and was not done");
}

#[test]
fn quitting_an_app_the_user_named_runs_at_once_but_a_skill_step_asks() {
    use crate::brain::instant::recognize;
    use crate::platform::fake::RecordedAction;
    use crate::platform::{AppControl, AppId, AppInfo, AppRef};
    use crate::skills::SkillStep;
    let p = fixture::platform();
    p.add_app(AppInfo {
        id: AppId("com.example.calculator".into()),
        name: "Calculator".into(),
        pid: 77,
    });
    let m = ScriptedModel::new(Vec::<String>::new());
    let c = Answer(false, RefCell::new(0));
    let s = session(&p, &m, &c, None, switch());
    let mut gctx = ctx(Mode::Assist);
    let quits = |p: &FakePlatform| {
        p.actions()
            .iter()
            .filter(|a| matches!(a, RecordedAction::Quit(_)))
            .count()
    };

    // Not running: nothing to quit, so the planner gets the request.
    assert_eq!(
        s.run_instant(
            recognize("quit calculator").unwrap(),
            &mut gctx,
            &mut |_| {}
        ),
        None
    );

    p.launch(&AppRef::Name("Calculator".into())).unwrap();
    let r = s.run_instant(
        recognize("quit the calculator").unwrap(),
        &mut gctx,
        &mut |_| {},
    );
    assert_eq!(
        r,
        Some(TurnResult::Done("Asked Calculator to quit.".into()))
    );
    assert_eq!(*c.1.borrow(), 0, "no card for what the user said");
    assert_eq!(quits(&p), 1);
    assert!(p.running_apps().unwrap().is_empty());

    // Inside a saved skill the user did not name it: it asks first.
    p.launch(&AppRef::Name("Calculator".into())).unwrap();
    let step = SkillStep {
        action: Action::Quit {
            app: "Calculator".into(),
            why: None,
        },
        target: None,
    };
    let r = s.run_skill(&[step], &mut gctx, &mut |_| {});
    assert!(matches!(r, TurnResult::NeedsReplan(_)), "{r:?}");
    assert_eq!(*c.1.borrow(), 1, "the skill step asked");
    assert_eq!(quits(&p), 1, "and was not done");
}
