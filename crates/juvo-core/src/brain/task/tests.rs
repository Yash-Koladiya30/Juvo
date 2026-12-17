use super::*;
use crate::brain::model::ScriptedModel;
use crate::brain::session::Confirmer;
use crate::eyes::{ElementList, ListOptions};
use crate::guard::PendingConfirmation;
use crate::mode::Mode;
use crate::platform::fake::{fixture, FakePlatform};
use crate::platform::{AccessibilityTree, AppId, TreeScope};
use crate::settings::Safety;
use crate::stop::{StopSwitch, StopToken};
use std::sync::Arc;

struct Yes;
impl Confirmer for Yes {
    fn confirm(&self, _: &PendingConfirmation, _: Duration) -> bool {
        true
    }
}

fn id(p: &FakePlatform, name: &str) -> u32 {
    ElementList::from_tree(
        &p.snapshot(&TreeScope::FocusedWindow).unwrap(),
        &ListOptions::default(),
    )
    .elements
    .iter()
    .find(|e| e.name == name)
    .unwrap()
    .id
}

fn run(p: &FakePlatform, m: &ScriptedModel, request: &str, limits: Safety) -> TaskOutcome {
    let s = Session {
        platform: p,
        model: m,
        stop: Arc::new(StopSwitch::new(
            StopToken::new(),
            Duration::from_millis(600),
        )),
        confirmer: &Yes,
        audit: None,
        scope: TreeScope::FocusedWindow,
        halo: Duration::ZERO,
        use_grammar: true,
        settle: Duration::from_millis(100),
        decider: None,
    };
    let mut ctx = GuardContext::new(Mode::Assist, limits);
    ctx.target_app = Some(AppId(fixture::APP.into()));
    run_task(&s, request, &mut ctx, &mut |_| {})
}

#[test]
fn replans_after_a_problem_then_finishes() {
    let p = fixture::platform();
    let (remember, save) = (id(&p, "Remember me"), id(&p, "Save"));
    let m = ScriptedModel::new([
        format!("{{\"act\":\"click\",\"target\":{{\"id\":{remember}}}}}\n"),
        format!("{{\"act\":\"click\",\"target\":{{\"id\":{save}}}}}\n"),
        "{\"act\":\"done\",\"summary\":\"Saved.\"}\n".to_string(),
    ]);
    let out = run(&p, &m, "save the form", Safety::default());
    assert_eq!(out.result, TaskResult::Done("Saved.".into()));
    assert_eq!((out.turns, out.replans), (3, 2));
    let reqs = m.requests.lock().unwrap();
    assert!(reqs[1]
        .prompt
        .contains("Problem: no visible change after clicking"));
    assert!(
        reqs[2].prompt.contains("\"act\":\"click\""),
        "history lists earlier actions"
    );
}

#[test]
fn gives_up_after_max_replans() {
    let p = fixture::platform();
    let m = ScriptedModel::new(vec!["garbage\n".to_string(); 20]);
    let limits = Safety {
        max_replans: 2,
        ..Safety::default()
    };
    let out = run(&p, &m, "do something", limits);
    assert!(matches!(out.result, TaskResult::GaveUp(_)));
    assert_eq!(out.turns, 3);
}

#[test]
fn instant_intents_skip_the_planner() {
    let p = fixture::platform();
    let m = ScriptedModel::new(Vec::<String>::new());
    let out = run(&p, &m, "mute", Safety::default());
    assert!(out.used_instant);
    assert_eq!(out.result, TaskResult::Done("Mute".into()));
    assert!(m.requests.lock().unwrap().is_empty());
}

#[test]
fn repeated_identical_change_stops_the_task() {
    let p = fixture::platform();
    let remember = id(&p, "Remember me");
    let line = format!("{{\"act\":\"click\",\"target\":{{\"id\":{remember}}}}}\n");
    let m = ScriptedModel::new(vec![line; 6]);
    let out = run(&p, &m, "x", Safety::default());
    assert!(
        matches!(&out.result, TaskResult::GaveUp(why) if why.contains("Repeated")),
        "{out:?}"
    );
}

#[test]
fn opening_something_that_is_not_an_app_goes_to_the_planner() {
    let p = fixture::platform();
    let save = id(&p, "Save");
    let m = ScriptedModel::new([format!(
        "{{\"act\":\"click\",\"target\":{{\"id\":{save}}}}}\n{{\"act\":\"done\",\"summary\":\"ok\"}}\n"
    )]);
    let o = run(&p, &m, "go to the saved page", Safety::default());
    assert_eq!(o.result, TaskResult::Done("ok".into()));
    assert!(!o.used_instant);
    assert_eq!((o.turns, o.replans), (1, 0));
}

#[test]
fn other_launch_failures_do_not_retry_with_the_planner() {
    use crate::platform::fake::FakeOp;
    use crate::platform::PlatformError;
    let p = fixture::platform();
    p.fail_next(FakeOp::Launch, PlatformError::Timeout);
    let m = ScriptedModel::new(Vec::<String>::new());
    let o = run(&p, &m, "open notes", Safety::default());
    assert!(matches!(o.result, TaskResult::GaveUp(_)));
    assert!(o.used_instant);
    assert!(m.requests.lock().unwrap().is_empty());
}
