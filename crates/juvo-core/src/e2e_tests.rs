//! End-to-end checks of the eyes → guard → hands pipeline against the
//! scripted fixture (`platform::fake::fixture`). Nothing here touches the
//! real screen, mouse or keyboard.

use std::time::Duration;

use crate::action::parse_action_line;
use crate::audit::{AuditEntry, AuditFilter, AuditLog, AuditResult};
use crate::eyes::{mask_secure_fields, ElementList, ListOptions, Masked};
use crate::guard::{Guard, GuardContext, Verdict};
use crate::hands::{Hands, Outcome};
use crate::mode::Mode;
use crate::platform::fake::{fixture, FakePlatform, RecordedAction};
use crate::platform::{
    AccessibilityTree, AppId, CaptureTarget, DisplayId, ScreenSource, TreeScope,
};
use crate::settings::Safety;
use crate::stop::StopToken;

struct Run {
    shown: Vec<String>,
    outcomes: Vec<Outcome>,
    denied: Vec<String>,
    confirms: Vec<String>,
}

/// Plays scripted planner lines through the real pipeline, refreshing the
/// element list before each line as the live loop will.
fn play(
    p: &FakePlatform,
    mode: Mode,
    lines: &[&str],
    accept_confirms: bool,
    audit: Option<&AuditLog>,
) -> Run {
    let guard = Guard::new();
    let hands = Hands::new(p, StopToken::new()).with_halo(Duration::ZERO);
    let mut ctx = GuardContext::new(mode, Safety::default());
    ctx.target_app = Some(AppId(fixture::APP.into()));
    let mut run = Run {
        shown: vec![],
        outcomes: vec![],
        denied: vec![],
        confirms: vec![],
    };
    for line in lines {
        let tree = p.snapshot(&TreeScope::FocusedWindow).unwrap();
        let list = ElementList::from_tree(&tree, &ListOptions::default());
        let action = parse_action_line(line).unwrap();
        let verdict = guard.check(&action, &ctx, |id| list.get(id));
        let target = match action.target() {
            Some(crate::action::Target::Element { id }) => list.get(id).cloned(),
            _ => None,
        };
        let (result, via) = match verdict {
            Verdict::ShowOnly { target } => {
                if let Some(t) = &target {
                    hands.show(t).unwrap();
                    run.shown.push(t.name.clone());
                }
                (AuditResult::Done, Some("preview"))
            }
            Verdict::Allow(a) => {
                run.outcomes.push(hands.execute(&a).unwrap());
                ctx.steps_taken += 1;
                ctx.recent.push(action.clone());
                (AuditResult::Done, Some("accessibility"))
            }
            Verdict::Confirm(c) => {
                run.confirms.push(format!("{:?}", c.reason));
                if accept_confirms {
                    run.outcomes.push(hands.execute(&c.accept()).unwrap());
                    (AuditResult::Confirmed, Some("accessibility"))
                } else {
                    (AuditResult::Cancelled, None)
                }
            }
            Verdict::Deny(r) => {
                run.denied.push(format!("{r:?}"));
                (
                    AuditResult::Denied {
                        reason: format!("{r:?}"),
                    },
                    None,
                )
            }
        };
        if let Some(log) = audit {
            let entry = AuditEntry::for_action(
                &action,
                target.as_ref(),
                Some(fixture::APP),
                mode,
                via,
                result,
            );
            log.record(&entry).unwrap();
        }
    }
    run
}

fn id(p: &FakePlatform, name: &str) -> u32 {
    let tree = p.snapshot(&TreeScope::FocusedWindow).unwrap();
    ElementList::from_tree(&tree, &ListOptions::default())
        .elements
        .iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("no element {name:?}"))
        .id
}

#[test]
fn preview_highlights_every_target_and_changes_nothing() {
    let p = fixture::platform();
    let (name, save, delete) = (id(&p, "Name"), id(&p, "Save"), id(&p, "Delete account"));
    let lines = [
        format!(r#"{{"act":"type","target":{{"id":{name}}},"text":"Priya"}}"#),
        format!(r#"{{"act":"click","target":{{"id":{save}}}}}"#),
        format!(r#"{{"act":"click","target":{{"id":{delete}}}}}"#),
        r#"{"act":"key","keys":["ctrl","s"]}"#.to_string(),
        r#"{"act":"done","summary":"previewed"}"#.to_string(),
    ];
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let run = play(&p, Mode::Preview, &refs, true, None);
    assert_eq!(run.shown, vec!["Name", "Save", "Delete account"]);
    assert_eq!(
        p.current_screen().as_deref(),
        Some("fixture"),
        "preview must not change the app"
    );
    let acted = p.actions().into_iter().filter(|a| {
        !matches!(
            a,
            RecordedAction::ShowOverlay(_) | RecordedAction::ClearOverlay
        )
    });
    assert_eq!(acted.count(), 0, "preview may only draw overlays");
    assert!(matches!(run.outcomes.last(), Some(Outcome::Finished(_))));
}

#[test]
fn assist_fills_and_saves_through_accessibility() {
    let p = fixture::platform();
    let (name, save) = (id(&p, "Name"), id(&p, "Save"));
    let lines = [
        format!(r#"{{"act":"type","target":{{"id":{name}}},"text":"Priya"}}"#),
        format!(r#"{{"act":"click","target":{{"id":{save}}}}}"#),
    ];
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let run = play(&p, Mode::Assist, &refs, false, None);
    assert!(
        run.denied.is_empty() && run.confirms.is_empty(),
        "{:?} {:?}",
        run.denied,
        run.confirms
    );
    assert_eq!(p.current_screen().as_deref(), Some("fixture-saved"));
    assert!(p.actions().iter().all(|a| !a.is_raw_input()));
}

#[test]
fn risky_button_asks_and_cancel_keeps_app_unchanged() {
    let p = fixture::platform();
    let delete = id(&p, "Delete account");
    let line = format!(r#"{{"act":"click","target":{{"id":{delete}}}}}"#);
    let run = play(&p, Mode::Assist, &[&line], false, None);
    assert_eq!(run.confirms.len(), 1);
    assert!(run.confirms[0].contains("Delete account"));
    assert_eq!(p.current_screen().as_deref(), Some("fixture"));
}

#[test]
fn secret_never_reaches_elements_frames_or_audit() {
    let p = fixture::platform();
    let dir = tempfile::tempdir().unwrap();
    let log = AuditLog::new(dir.path());
    let tree = p.snapshot(&TreeScope::FocusedWindow).unwrap();
    let list = ElementList::from_tree(&tree, &ListOptions::default());
    assert!(!list.render().contains(fixture::SECRET));
    assert!(tree
        .walk()
        .all(|n| n.value.as_deref() != Some(fixture::SECRET)));

    let frame = p.capture(CaptureTarget::Display(DisplayId(1))).unwrap();
    let Masked::Ready { masked, .. } = mask_secure_fields(&frame, Some(&tree)) else {
        panic!("frame held")
    };
    assert_eq!(masked, 1);

    let pw = id(&p, "Password");
    let line = format!(
        r#"{{"act":"type","target":{{"id":{pw}}},"text":"{}"}}"#,
        fixture::SECRET
    );
    let run = play(&p, Mode::Assist, &[&line], true, Some(&log));
    assert_eq!(run.confirms, vec!["Credentials"]);
    let entries = log.read(&AuditFilter::default()).unwrap();
    assert_eq!(entries.len(), 1);
    let raw: String = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
        .collect();
    assert!(!raw.contains(fixture::SECRET));
}

#[test]
fn dialog_flow_with_confirmation() {
    let p = fixture::platform();
    let delete = id(&p, "Delete account");
    let open = format!(r#"{{"act":"click","target":{{"id":{delete}}}}}"#);
    play(&p, Mode::Assist, &[&open], true, None);
    assert_eq!(p.current_screen().as_deref(), Some("fixture-delete-dialog"));
    // Dialog controls are listed first.
    let tree = p.snapshot(&TreeScope::FocusedWindow).unwrap();
    let list = ElementList::from_tree(&tree, &ListOptions::default());
    assert_eq!(list.elements[0].context.as_deref(), Some("Delete account?"));
    let cancel = id(&p, "Cancel");
    let line = format!(r#"{{"act":"click","target":{{"id":{cancel}}}}}"#);
    let run = play(&p, Mode::Assist, &[&line], false, None);
    assert!(run.confirms.is_empty(), "Cancel is a back-out button");
    assert_eq!(p.current_screen().as_deref(), Some("fixture"));
}
