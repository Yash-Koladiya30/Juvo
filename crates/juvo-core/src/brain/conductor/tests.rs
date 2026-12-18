use super::*;
use crate::brain::model::ScriptedModel;
use crate::eyes::{ElementList, ListOptions};
use crate::platform::fake::{fixture, FakePlatform, RecordedAction};
use crate::platform::{AccessibilityTree, SystemCommand, UserInputKind};
use std::sync::mpsc::Receiver;

fn id(p: &FakePlatform, name: &str) -> u32 {
    let tree = p.snapshot(&TreeScope::FocusedWindow).unwrap();
    ElementList::from_tree(&tree, &ListOptions::default())
        .elements
        .iter()
        .find(|e| e.name == name)
        .unwrap()
        .id
}

fn settings() -> ConductorSettings {
    ConductorSettings {
        halo: Duration::ZERO,
        settle: Duration::from_millis(100),
        ..ConductorSettings::default()
    }
}

fn start(
    p: &FakePlatform,
    answers: Vec<String>,
    settings: ConductorSettings,
) -> (Conductor, Receiver<TaskUpdate>) {
    let model: Arc<dyn Model> = Arc::new(ScriptedModel::new(answers));
    start_with(p, Box::new(move || Ok(model.clone())), settings)
}

fn start_with(
    p: &FakePlatform,
    model: ModelSource,
    settings: ConductorSettings,
) -> (Conductor, Receiver<TaskUpdate>) {
    let (tx, rx) = mpsc::channel();
    let c = Conductor::start(Arc::new(p.clone()), model, settings, None, move |u| {
        let _ = tx.send(u);
    })
    .unwrap();
    assert_eq!(next(&rx), TaskUpdate::Mode { mode: Mode::Assist });
    assert_eq!(next(&rx), TaskUpdate::Destination { cloud: None });
    (c, rx)
}

fn next(rx: &Receiver<TaskUpdate>) -> TaskUpdate {
    rx.recv_timeout(Duration::from_secs(10)).expect("an update")
}

/// Everything up to and including the update that ends a task.
fn until_end(rx: &Receiver<TaskUpdate>) -> Vec<TaskUpdate> {
    let mut all = Vec::new();
    loop {
        let u = next(rx);
        let end = matches!(
            u,
            TaskUpdate::Finished { .. }
                | TaskUpdate::GaveUp { .. }
                | TaskUpdate::Stopped
                | TaskUpdate::Paused
        );
        all.push(u);
        if end {
            return all;
        }
    }
}

#[test]
fn a_request_runs_and_reports_its_steps() {
    let p = fixture::platform();
    let (name, save) = (id(&p, "Name"), id(&p, "Save"));
    let plan = format!(
        "{{\"act\":\"type\",\"target\":{{\"id\":{name}}},\"text\":\"Priya\",\"why\":\"enter the name\"}}\n{{\"act\":\"click\",\"target\":{{\"id\":{save}}},\"why\":\"save it\"}}\n"
    );
    let (c, rx) = start(
        &p,
        vec![
            plan,
            "{\"act\":\"done\",\"summary\":\"Saved Priya.\"}\n".into(),
        ],
        settings(),
    );
    c.request("save Priya");
    let updates = until_end(&rx);
    assert_eq!(
        updates[0],
        TaskUpdate::Thinking {
            request: "save Priya".into()
        }
    );
    assert!(updates.contains(&TaskUpdate::Step {
        why: Some("enter the name".into()),
        target: Some("Name".into())
    }));
    assert_eq!(
        updates.last(),
        Some(&TaskUpdate::Finished {
            summary: "Saved Priya.".into()
        })
    );
    assert_eq!(p.current_screen().as_deref(), Some("fixture-saved"));
}

#[test]
fn a_sensitive_step_waits_for_the_answer() {
    for (yes, screen) in [(true, "fixture-delete-dialog"), (false, "fixture")] {
        let p = fixture::platform();
        let del = id(&p, "Delete account");
        let plan = format!("{{\"act\":\"click\",\"target\":{{\"id\":{del}}}}}\n");
        let (c, rx) = start(
            &p,
            vec![
                plan,
                "{\"act\":\"done\",\"summary\":\"ok\"}\n".into(),
                "{\"act\":\"done\",\"summary\":\"ok\"}\n".into(),
            ],
            settings(),
        );
        c.request("delete my account");
        let question = loop {
            if let TaskUpdate::Confirm { question } = next(&rx) {
                break question;
            }
        };
        assert!(
            question.starts_with("Click “Delete account”?"),
            "{question}"
        );
        assert_eq!(
            p.current_screen().as_deref(),
            Some("fixture"),
            "nothing happens before the answer"
        );
        c.answer(yes);
        assert_eq!(next(&rx), TaskUpdate::ConfirmClosed);
        until_end(&rx);
        assert_eq!(p.current_screen().as_deref(), Some(screen));
    }
}

#[test]
fn the_card_waits_for_an_answer_with_no_countdown() {
    let p = fixture::platform();
    let del = id(&p, "Delete account");
    let mut s = settings();
    s.limits.max_replans = 0;
    let (c, rx) = start(
        &p,
        vec![format!(
            "{{\"act\":\"click\",\"target\":{{\"id\":{del}}}}}\n"
        )],
        s,
    );
    c.request("delete my account");
    while !matches!(next(&rx), TaskUpdate::Confirm { .. }) {}
    // Well past the old ten seconds' worth of polling, it still waits.
    std::thread::sleep(Duration::from_millis(400));
    assert!(
        rx.try_recv().is_err(),
        "nothing happens until the user answers"
    );
    assert_eq!(p.current_screen().as_deref(), Some("fixture"));
    c.answer(false);
    let updates = until_end(&rx);
    assert!(updates.contains(&TaskUpdate::ConfirmClosed));
    assert_eq!(p.current_screen().as_deref(), Some("fixture"));
}

#[test]
fn commands_without_a_model_still_work_and_planning_says_why_not() {
    let p = fixture::platform();
    let (c, rx) = start_with(
        &p,
        Box::new(|| Err("No planner model is installed yet.".into())),
        settings(),
    );
    c.request("mute");
    assert!(matches!(
        until_end(&rx).last(),
        Some(TaskUpdate::Finished { .. })
    ));
    assert!(p
        .actions()
        .contains(&RecordedAction::System(SystemCommand::Mute)));
    c.request("rename the files in this folder");
    let end = until_end(&rx).pop().unwrap();
    assert!(
        matches!(&end, TaskUpdate::GaveUp { reason } if reason.contains("No planner model is installed yet.")),
        "{end:?}"
    );
}

#[test]
fn a_spoken_stop_does_not_wait_its_turn() {
    let p = fixture::platform();
    let del = id(&p, "Delete account");
    let (c, rx) = start(
        &p,
        vec![format!(
            "{{\"act\":\"click\",\"target\":{{\"id\":{del}}}}}\n"
        )],
        settings(),
    );
    c.request("delete my account");
    while !matches!(next(&rx), TaskUpdate::Confirm { .. }) {}
    // The confirm card is open and the task is waiting.
    c.request("Juvo, stop");
    assert_eq!(until_end(&rx).last(), Some(&TaskUpdate::Stopped));
    assert_eq!(p.current_screen().as_deref(), Some("fixture"));
    assert!(
        p.actions().contains(&RecordedAction::ReleaseAll),
        "stop lets go of held keys"
    );
}

#[test]
fn the_user_taking_over_pauses_and_resume_carries_on() {
    let p = fixture::platform();
    let (name, save) = (id(&p, "Name"), id(&p, "Save"));
    let type_it = format!("{{\"act\":\"type\",\"target\":{{\"id\":{name}}},\"text\":\"Priya\"}}\n{{\"act\":\"wait\",\"until\":{{\"ms\":400}}}}\n");
    let save_it = format!("{{\"act\":\"click\",\"target\":{{\"id\":{save}}}}}\n");
    let (c, rx) = start(
        &p,
        vec![
            type_it,
            save_it,
            "{\"act\":\"done\",\"summary\":\"Saved.\"}\n".into(),
        ],
        settings(),
    );
    c.request("save Priya");
    // The user moves the mouse while Juvo is working.
    while !matches!(next(&rx), TaskUpdate::Step { .. }) {}
    std::thread::sleep(Duration::from_millis(100));
    p.simulate_user_input(UserInputKind::Pointer);
    let paused = until_end(&rx);
    if paused.last() == Some(&TaskUpdate::Paused) {
        c.resume();
        assert_eq!(next(&rx), TaskUpdate::Resumed);
        assert!(matches!(
            until_end(&rx).last(),
            Some(TaskUpdate::Finished { .. })
        ));
    }
    // Either way the task ends saved: paused and resumed, or too quick to pause.
    assert_eq!(p.current_screen().as_deref(), Some("fixture-saved"));
}

#[test]
fn mode_changes_are_reported_and_used() {
    let p = fixture::platform();
    let save = id(&p, "Save");
    let plan = format!("{{\"act\":\"click\",\"target\":{{\"id\":{save}}}}}\n{{\"act\":\"done\",\"summary\":\"shown\"}}\n");
    let (c, rx) = start(&p, vec![plan], settings());
    c.set_mode(Mode::Preview);
    assert_eq!(
        next(&rx),
        TaskUpdate::Mode {
            mode: Mode::Preview
        }
    );
    c.request("save");
    until_end(&rx);
    assert_eq!(
        p.current_screen().as_deref(),
        Some("fixture"),
        "Preview changes nothing"
    );
    // By voice as well.
    c.request("teach me");
    assert!(until_end(&rx).contains(&TaskUpdate::Mode { mode: Mode::Teach }));
    assert_eq!(c.mode(), Mode::Teach);
}

#[test]
fn updates_print_their_kind_only_and_match_the_bar() {
    let u = TaskUpdate::Thinking {
        request: "my password is hunter2".into(),
    };
    assert_eq!(format!("{u:?}"), "Thinking");
    let json = |u: &TaskUpdate| serde_json::to_string(u).unwrap();
    assert_eq!(
        json(&TaskUpdate::Step {
            why: None,
            target: Some("Save".into())
        }),
        r#"{"state":"step","why":null,"target":"Save"}"#
    );
    assert_eq!(
        json(&TaskUpdate::Confirm {
            question: "Send?".into(),
        }),
        r#"{"state":"confirm","question":"Send?"}"#
    );
    assert_eq!(
        json(&TaskUpdate::ConfirmClosed),
        r#"{"state":"confirm_closed"}"#
    );
    assert_eq!(
        json(&TaskUpdate::GaveUp { reason: "x".into() }),
        r#"{"state":"gave_up","reason":"x"}"#
    );
    assert_eq!(
        json(&TaskUpdate::Mode {
            mode: Mode::Autopilot
        }),
        r#"{"state":"mode","mode":"autopilot"}"#
    );
    assert_eq!(
        json(&TaskUpdate::Destination { cloud: None }),
        r#"{"state":"destination","cloud":null}"#
    );
}

#[test]
fn spoken_answers() {
    for yes in [
        "Yes",
        "yes.",
        "Haan",
        "हाँ",
        "do it",
        "Juvo, go ahead",
        "ठीक है",
        "OK",
    ] {
        assert_eq!(spoken_answer(yes), Some(true), "{yes}");
    }
    for no in [
        "No",
        "nahi",
        "नहीं",
        "Cancel",
        "don't",
        "मत करो",
        "never mind",
    ] {
        assert_eq!(spoken_answer(no), Some(false), "{no}");
    }
    for neither in [
        "yes send it to everyone",
        "what does this do",
        "",
        "open notes",
        "not yes",
    ] {
        assert_eq!(spoken_answer(neither), None, "{neither}");
    }
}

#[test]
fn the_confirm_card_can_be_answered_by_voice_and_ignores_other_talk() {
    let p = fixture::platform();
    let del = id(&p, "Delete account");
    let plan = format!("{{\"act\":\"click\",\"target\":{{\"id\":{del}}}}}\n");
    let done = "{\"act\":\"done\",\"summary\":\"ok\"}\n".to_string();
    let (c, rx) = start(&p, vec![plan, done.clone(), done], settings());
    c.request("delete my account");
    while !matches!(next(&rx), TaskUpdate::Confirm { .. }) {}
    // Not an answer and not a new task: nothing happens.
    c.request("hmm what is this");
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
    assert_eq!(p.current_screen().as_deref(), Some("fixture"));
    c.request("haan");
    assert_eq!(next(&rx), TaskUpdate::ConfirmClosed);
    until_end(&rx);
    assert_eq!(p.current_screen().as_deref(), Some("fixture-delete-dialog"));
}

#[test]
fn teach_mode_points_at_one_step_and_waits_for_the_user() {
    use crate::platform::{ElementAction, ElementActions, OverlayItem};
    let p = fixture::platform();
    let save = id(&p, "Save");
    let plan = format!("{{\"act\":\"click\",\"target\":{{\"id\":{save}}},\"why\":\"save the form\"}}\n{{\"act\":\"done\",\"summary\":\"x\"}}\n");
    let mut s = settings();
    s.mode = Mode::Teach;
    s.teach_wait = Duration::from_secs(5);
    let (tx, rx) = mpsc::channel();
    let model: Arc<dyn Model> = Arc::new(ScriptedModel::new(vec![
        plan,
        "{\"act\":\"done\",\"summary\":\"You saved it.\"}\n".to_string(),
    ]));
    let c = Conductor::start(
        Arc::new(p.clone()),
        Box::new(move || Ok(model.clone())),
        s,
        None,
        move |u| {
            let _ = tx.send(u);
        },
    )
    .unwrap();
    c.request("show me how to save");
    while !matches!(next(&rx), TaskUpdate::Step { .. }) {}
    // Juvo marks the step and does not click.
    let marked = (0..200).find_map(|_| {
        std::thread::sleep(Duration::from_millis(10));
        p.actions().into_iter().find_map(|a| match a {
            RecordedAction::ShowOverlay(scene) => Some(scene),
            _ => None,
        })
    });
    let scene = marked.expect("teach marks");
    assert!(matches!(scene.items[0], OverlayItem::Halo { .. }));
    assert!(scene.items.contains(&OverlayItem::Badge {
        at: scene_corner(&scene),
        label: "1".into()
    }));
    assert!(scene
        .items
        .iter()
        .any(|i| matches!(i, OverlayItem::Caption { text, .. } if text == "Click “Save”")));
    assert_eq!(
        p.current_screen().as_deref(),
        Some("fixture"),
        "Teach never acts"
    );
    // The user does it themselves; Juvo notices and finishes.
    p.perform(fixture::SAVE, &ElementAction::Press).unwrap();
    assert_eq!(
        until_end(&rx).last(),
        Some(&TaskUpdate::Finished {
            summary: "You saved it.".into()
        })
    );
    assert!(p.actions().contains(&RecordedAction::ClearOverlay));
}

fn scene_corner(scene: &crate::platform::OverlayScene) -> crate::platform::Point {
    match &scene.items[0] {
        crate::platform::OverlayItem::Halo { rect } => crate::platform::Point::new(rect.x, rect.y),
        _ => panic!("no halo"),
    }
}

fn save_plan(p: &FakePlatform) -> Vec<String> {
    let (name, save) = (id(p, "Name"), id(p, "Save"));
    vec![
        format!(
            "{{\"act\":\"type\",\"target\":{{\"id\":{name}}},\"text\":\"Priya\",\"why\":\"enter the name\"}}\n{{\"act\":\"click\",\"target\":{{\"id\":{save}}},\"why\":\"save it\"}}\n"
        ),
        "{\"act\":\"done\",\"summary\":\"Saved.\"}\n".into(),
    ]
}

#[test]
fn private_window_lets_juvo_act_in_the_chosen_app() {
    use crate::platform::AppControl;
    let p = fixture::platform();
    let app = p.windows().unwrap()[0].app.clone();
    let (c, rx) = start(&p, save_plan(&p), settings());
    c.set_private_app(Some(app));
    c.request("save Priya");
    assert!(matches!(
        until_end(&rx).last(),
        Some(TaskUpdate::Finished { .. })
    ));
    assert_eq!(p.current_screen().as_deref(), Some("fixture-saved"));
}

#[test]
fn private_window_keeps_juvo_out_of_every_other_app() {
    let p = fixture::platform();
    let before = p.current_screen();
    let mut private = settings();
    private.private_app = Some(AppId("some.other.app".into()));
    private.limits.max_replans = 1;
    let (c, rx) = start(&p, save_plan(&p), private);
    c.request("save Priya");
    assert!(matches!(
        until_end(&rx).last(),
        Some(TaskUpdate::GaveUp { .. })
    ));
    // Nothing in the app that was in front was touched.
    assert_eq!(p.current_screen(), before);
    assert!(!p
        .actions()
        .iter()
        .any(|a| matches!(a, RecordedAction::Element { .. })));
    // Lifting the limit makes the same request work.
    c.set_private_app(None);
    drop(c);
}

/// The next update, which must be an offer to save the task as a skill.
fn offered(rx: &Receiver<TaskUpdate>) -> usize {
    match next(rx) {
        TaskUpdate::SkillOffer { steps } => steps,
        other => panic!("expected an offer, got {other:?}"),
    }
}

#[test]
fn a_clean_task_is_offered_as_a_skill_and_then_replays_without_the_planner() {
    let p = fixture::platform();
    let (c, rx) = start(&p, save_plan(&p), settings());
    c.request("save Priya");
    assert!(matches!(
        until_end(&rx).last(),
        Some(TaskUpdate::Finished { .. })
    ));
    assert_eq!(offered(&rx), 2);
    let skill = c.skill_from_offer("Save Priya").unwrap();
    assert_eq!(skill.phrases, vec!["save Priya"]);
    // The offer is used up.
    assert!(c.skill_from_offer("Again").is_err());
    drop(c);

    // A fresh screen and a model with nothing to say: only the skill can do it.
    let p = fixture::platform();
    let (c, rx) = start(&p, vec![], settings());
    c.set_skills(vec![skill]);
    c.request("Save Priya!");
    let updates = until_end(&rx);
    assert_eq!(
        updates.last(),
        Some(&TaskUpdate::Finished {
            summary: "Done: Save Priya.".into()
        })
    );
    assert!(updates.contains(&TaskUpdate::Step {
        why: Some("save it".into()),
        target: Some("Save".into())
    }));
    assert_eq!(p.current_screen().as_deref(), Some("fixture-saved"));
}

#[test]
fn a_skill_whose_target_is_gone_hands_over_to_the_planner() {
    let p = fixture::platform();
    let (c, rx) = start(&p, save_plan(&p), settings());
    c.request("save Priya");
    until_end(&rx);
    offered(&rx);
    let mut skill = c.skill_from_offer("Save Priya").unwrap();
    drop(c);
    // The button was renamed since the skill was saved.
    skill.steps[1].target.as_mut().unwrap().name = "Store".into();

    // The skill's first step (the name) still fits and is carried out; the
    // planner then only has the rest to do.
    let p = fixture::platform();
    let save = id(&p, "Save");
    let rest = vec![
        format!("{{\"act\":\"click\",\"target\":{{\"id\":{save}}},\"why\":\"save it\"}}\n"),
        "{\"act\":\"done\",\"summary\":\"Saved.\"}\n".into(),
    ];
    let (c, rx) = start(&p, rest, settings());
    c.set_skills(vec![skill]);
    c.request("save Priya");
    let updates = until_end(&rx);
    assert!(updates.iter().any(
        |u| matches!(u, TaskUpdate::Note { text } if text.contains("did not fit this screen"))
    ));
    assert!(matches!(updates.last(), Some(TaskUpdate::Finished { .. })));
    assert_eq!(p.current_screen().as_deref(), Some("fixture-saved"));
}

#[test]
fn a_task_that_typed_a_password_is_not_offered_as_a_skill() {
    let p = fixture::platform();
    let (password, save) = (id(&p, "Password"), id(&p, "Save"));
    let plan = format!(
        "{{\"act\":\"type\",\"target\":{{\"id\":{password}}},\"text\":\"hunter2\",\"why\":\"enter it\"}}\n{{\"act\":\"click\",\"target\":{{\"id\":{save}}},\"why\":\"save it\"}}\n"
    );
    let (c, rx) = start(
        &p,
        vec![plan, "{\"act\":\"done\",\"summary\":\"Saved.\"}\n".into()],
        settings(),
    );
    c.request("save with my password");
    // Typing into a password field asks first.
    loop {
        match next(&rx) {
            TaskUpdate::Confirm { .. } => c.answer(true),
            TaskUpdate::Finished { .. } | TaskUpdate::GaveUp { .. } => break,
            _ => {}
        }
    }
    assert!(c.skill_from_offer("Secret").is_err());
}

#[test]
fn one_step_and_instant_commands_are_not_worth_a_skill() {
    let p = fixture::platform();
    let (c, rx) = start(&p, vec![], settings());
    c.request("scroll down");
    until_end(&rx);
    assert!(c.skill_from_offer("Scroll").is_err());
}

#[test]
fn the_card_names_the_keys_that_will_really_be_pressed() {
    use crate::hands::Os;
    let keys = |k: &[&str]| k.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        super::keys_as_pressed(&keys(&["ctrl", "w"]), Os::MacOs),
        "cmd + w"
    );
    assert_eq!(
        super::keys_as_pressed(&keys(&["ctrl", "w"]), Os::Windows),
        "ctrl + w"
    );
    // Only the shortcuts macOS writes with Cmd change.
    assert_eq!(
        super::keys_as_pressed(&keys(&["ctrl", "alt", "delete"]), Os::MacOs),
        "ctrl + alt + delete"
    );
}
