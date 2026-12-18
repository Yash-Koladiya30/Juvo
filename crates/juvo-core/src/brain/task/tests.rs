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

fn run(
    p: &FakePlatform,
    m: &dyn crate::brain::model::Model,
    request: &str,
    limits: Safety,
) -> TaskOutcome {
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
        teach_wait: Duration::from_millis(600),
        notes: &[],
        recent: &[],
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
    // Only the click without effect was a problem; looking again is normal.
    assert_eq!((out.turns, out.replans), (3, 1));
    let reqs = m.requests.lock().unwrap();
    assert!(reqs[1]
        .prompt
        .contains("Problem: no visible change after clicking"));
    assert!(
        reqs[2].prompt.contains(concat!(
            "- Clicked checkbox \"Remember me\" in \"Profile\"\n",
            "- Problem: no visible change after clicking\n",
            "- Clicked button \"Save\" in \"Profile\"\n",
        )),
        "history reads in order, by name: {}",
        reqs[2].prompt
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
        matches!(&out.result, TaskResult::GaveUp(why) if why.contains("already done twice")),
        "{out:?}"
    );
    let pressed = p
        .actions()
        .iter()
        .filter(|a| matches!(a, crate::platform::fake::RecordedAction::Element { .. }))
        .count();
    assert_eq!(pressed, 2, "the repeat never reached the app");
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

#[test]
fn long_tasks_do_not_run_out_of_replans() {
    // Ten screens, one step each: every turn ends by looking again.
    use crate::platform::fake::{el, window, FakeScreen, Trigger, UiNodeExt};
    use crate::platform::{ElementActionKind, ElementHandle, Rect, Role};
    let p = FakePlatform::new();
    for i in 0..=10u64 {
        let area = Rect::new(0.0, 0.0, 400.0, 300.0);
        p.add_screen(
            format!("page {i}"),
            FakeScreen {
                tree: el(1, Role::Window, "Wizard")
                    .at(0.0, 0.0, 400.0, 300.0)
                    .child(
                        el(100 + i, Role::Button, &format!("To page {}", i + 1))
                            .at(10.0, 10.0, 100.0, 24.0)
                            .can(&[ElementActionKind::Press]),
                    ),
                windows: vec![window(1, fixture::APP, "Wizard", area)],
                fill: [0, 0, 0, 255],
            },
        );
        p.on(
            &format!("page {i}"),
            Trigger::Element {
                element: ElementHandle(100 + i),
                kind: ElementActionKind::Press,
            },
            &format!("page {}", i + 1),
        );
    }
    // The button is number 1 on every page, so every action looks the same;
    // the repeat guard must see that they are different steps.
    let mut lines = vec!["{\"act\":\"click\",\"target\":{\"id\":1}}\n".to_owned(); 10];
    lines.push("{\"act\":\"done\",\"summary\":\"At the end.\"}\n".into());
    let m = ScriptedModel::new(lines);
    let out = run(&p, &m, "finish the wizard", Safety::default());
    assert_eq!(out.result, TaskResult::Done("At the end.".into()));
    assert_eq!((out.turns, out.replans), (11, 0));
}

#[test]
fn the_step_limit_still_ends_a_task() {
    let p = fixture::platform();
    let name = id(&p, "Name");
    let lines = (0..9)
        .map(|i| format!("{{\"act\":\"type\",\"target\":{{\"id\":{name}}},\"text\":\"{i}\"}}\n"));
    let m = ScriptedModel::new(lines);
    let limits = Safety {
        max_steps: 4,
        ..Safety::default()
    };
    let out = run(&p, &m, "x", limits);
    assert_eq!(
        out.result,
        TaskResult::GaveUp("the step limit was reached".into())
    );
    assert_eq!(out.turns, 5);
}

#[test]
fn a_blind_done_is_remembered_for_the_next_look() {
    let p = fixture::platform();
    let del = id(&p, "Delete account");
    let m = ScriptedModel::new([
        format!("{{\"act\":\"click\",\"target\":{{\"id\":{del}}}}}\n{{\"act\":\"done\",\"summary\":\"Opened the dialog.\"}}\n"),
        "{\"act\":\"done\",\"summary\":\"The dialog is open.\"}\n".to_owned(),
    ]);
    let o = run(&p, &m, "open the delete dialog", Safety::default());
    assert_eq!(o.result, TaskResult::Done("The dialog is open.".into()));
    assert_eq!((o.turns, o.replans), (2, 0));
    let reqs = m.requests.lock().unwrap();
    assert!(reqs[1]
        .prompt
        .contains("- Expected result: Opened the dialog. If the screen shows that, use done.\n"));
}

#[test]
fn clicking_a_text_field_puts_the_cursor_in_it_without_the_mouse() {
    use crate::platform::fake::RecordedAction;
    let p = fixture::platform();
    let name = id(&p, "Name");
    let m = ScriptedModel::new([format!(
        "{{\"act\":\"click\",\"target\":{{\"id\":{name}}}}}\n{{\"act\":\"done\",\"summary\":\"ok\"}}\n"
    )]);
    let o = run(
        &p,
        &m,
        "put the cursor in the name field",
        Safety::default(),
    );
    assert_eq!(o.result, TaskResult::Done("ok".into()));
    assert!(!p.actions().iter().any(RecordedAction::is_raw_input));
}

#[test]
fn a_model_that_cannot_be_used_ends_the_task_at_once() {
    use crate::brain::model::{GenRequest, GenStats, Model, ModelError};
    use std::ops::ControlFlow;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct NoKey(AtomicUsize);
    impl Model for NoKey {
        fn name(&self) -> &str {
            "no-key"
        }
        fn supports_vision(&self) -> bool {
            false
        }
        fn generate(
            &self,
            _: &GenRequest,
            _: &mut dyn FnMut(&str) -> ControlFlow<()>,
        ) -> Result<GenStats, ModelError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(ModelError::Unauthorized)
        }
    }
    let p = fixture::platform();
    let m = NoKey(AtomicUsize::new(0));
    let out = run(&p, &m, "save this form please", Safety::default());
    assert_eq!(
        out.result,
        TaskResult::GaveUp("the API key was not accepted".into())
    );
    assert_eq!(m.0.load(Ordering::SeqCst), 1, "asking again cannot help");
}
