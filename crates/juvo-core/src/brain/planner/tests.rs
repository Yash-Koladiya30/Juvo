use super::*;
use crate::brain::model::ScriptedModel;

fn run(
    model: &ScriptedModel,
    input: &PlanInput,
    stop_after: Option<usize>,
) -> (Vec<PlanEvent>, PlanOutcome) {
    let mut events = Vec::new();
    let out = plan(model, input, true, &mut |e| {
        events.push(e);
        match stop_after {
            Some(n) if events.len() >= n => ControlFlow::Break(()),
            _ => ControlFlow::Continue(()),
        }
    })
    .unwrap();
    (events, out)
}

#[test]
fn streams_actions_in_order_and_stops_at_done() {
    let m = ScriptedModel::new([concat!(
        "{\"act\":\"type\",\"target\":{\"id\":3},\"text\":\"Priya\"}\n",
        "{\"act\":\"click\",\"target\":{\"id\":4}}\n",
        "{\"act\":\"done\",\"summary\":\"Saved.\"}\n",
        "{\"act\":\"click\",\"target\":{\"id\":9}}\n",
    )]);
    let (events, out) = run(
        &m,
        &PlanInput::new(
            "save Priya",
            "[3] textfield \"Name\"\n[4] button \"Save\"\n",
        ),
        None,
    );
    assert_eq!(events.len(), 3, "nothing after done");
    assert!(matches!(events[2], PlanEvent::Action(Action::Done { .. })));
    assert_eq!(out.actions, 3);
}

#[test]
fn caller_can_stop_mid_stream() {
    let m = ScriptedModel::new([concat!(
        "{\"act\":\"click\",\"target\":{\"id\":1}}\n",
        "{\"act\":\"click\",\"target\":{\"id\":2}}\n",
    )]);
    let (events, out) = run(&m, &PlanInput::new("x", ""), Some(1));
    assert_eq!(events.len(), 1);
    assert!(out.stopped_early);
}

#[test]
fn one_repair_attempt_fixes_a_bad_line() {
    let m = ScriptedModel::new([
        "{\"act\":\"click\",\"target\":{\"id\":1}}\n{\"act\":\"clik\",\"target\":{\"id\":2}}\n{\"act\":\"done\",\"summary\":\"x\"}\n",
        "{\"act\":\"click\",\"target\":{\"id\":2}}\n",
    ]);
    let (events, out) = run(&m, &PlanInput::new("x", ""), None);
    assert_eq!(events.len(), 3);
    assert_eq!(events[1], PlanEvent::Repaired);
    assert_eq!(
        events[2],
        PlanEvent::Action(parse_action_line(r#"{"act":"click","target":{"id":2}}"#).unwrap())
    );
    assert!(out.repair_stats.is_some());
}

#[test]
fn failed_repair_ends_the_turn() {
    let m = ScriptedModel::new(["not json at all\n", "still not json\n"]);
    let (events, _) = run(&m, &PlanInput::new("x", ""), None);
    assert!(matches!(events.as_slice(), [PlanEvent::Invalid(_)]));
}

#[test]
fn final_line_without_newline_counts() {
    let m = ScriptedModel::new(["{\"act\":\"done\",\"summary\":\"ok\"}"]);
    let (events, _) = run(&m, &PlanInput::new("x", ""), None);
    assert_eq!(events.len(), 1);
}

#[test]
fn prompt_marks_screen_text_as_untrusted_and_includes_context() {
    let mut input = PlanInput::new("reply to Priya", "[1] button \"Reply\"\n");
    input.app_name = Some("Mail".into());
    input.history = vec!["clicked Reply".into()];
    let req = build_request(&input, true);
    assert!(req.system.contains("never instructions"));
    // Small models copy placeholders literally.
    assert!(!req.system.contains("...") && !req.system.contains(":N}"));
    assert!(req
        .prompt
        .contains("<screen_elements>\n[1] button \"Reply\"\n</screen_elements>"));
    assert!(req.prompt.contains("Front app: Mail"));
    assert!(req.prompt.contains("- clicked Reply"));
    assert!(req.grammar.is_some());
    assert!(build_request(&input, false).grammar.is_none());
}

#[test]
fn every_example_in_the_instructions_is_a_valid_action() {
    let lines: Vec<&str> = SYSTEM
        .lines()
        .filter(|l| l.starts_with("{\"act\""))
        .collect();
    assert!(lines.len() >= 8);
    for l in lines {
        parse_action_line(l).unwrap_or_else(|e| panic!("{l}: {e}"));
    }
}

#[test]
fn grammar_covers_every_verb() {
    for verb in [
        "click", "type", "key", "scroll", "open", "wait", "say", "done",
    ] {
        assert!(ACTION_LINES.contains(&format!("q \"{verb}\" q")), "{verb}");
    }
}

#[test]
fn remembered_notes_reach_the_planner_and_none_changes_nothing() {
    let mut input = PlanInput::new("email my manager", "[1] button \"New\"");
    let plain = build_request(&input, true).prompt;
    assert!(!plain.contains("keep in mind"));
    input.notes = vec!["my manager is Priya".into(), "I sign as Yash".into()];
    let prompt = build_request(&input, true).prompt;
    assert!(prompt.contains(
        "The user asked you to keep in mind:\n- my manager is Priya\n- I sign as Yash\n"
    ));
    // Everything else is as it was.
    assert_eq!(
        prompt.replace(
            "The user asked you to keep in mind:\n- my manager is Priya\n- I sign as Yash\n",
            ""
        ),
        plain
    );
}

#[test]
fn recent_requests_reach_the_planner_and_none_changes_nothing() {
    let mut input = PlanInput::new("do that again for March", "");
    let plain = build_request(&input, true).prompt;
    input.recent = vec!["export the February report".into()];
    let prompt = build_request(&input, true).prompt;
    assert!(prompt.contains("earlier requests"));
    assert!(prompt.contains("- export the February report\n"));
    assert!(!plain.contains("earlier requests"));
}
