use super::*;
use crate::action::parse_action_line;
use crate::platform::{ElementHandle, ElementStates, Rect, Role};

fn el(role: Role, name: &str, secure: bool) -> NumberedElement {
    NumberedElement {
        id: 1,
        handle: ElementHandle(1),
        role,
        name: name.into(),
        value: Some("field value".into()),
        bounds: Rect::new(0.0, 0.0, 1.0, 1.0),
        states: ElementStates {
            secure,
            ..Default::default()
        },
        actions: vec![],
        context: None,
    }
}

fn entry(line: &str, target: Option<&NumberedElement>, result: AuditResult) -> AuditEntry {
    AuditEntry::for_action(
        &parse_action_line(line).unwrap(),
        target,
        Some("app.mail"),
        Mode::Assist,
        Some("accessibility"),
        result,
    )
}

#[test]
fn entries_never_contain_content() {
    let dir = tempfile::tempdir().unwrap();
    let log = AuditLog::new(dir.path());
    let field = el(Role::TextField, "To", false);
    let pw = el(Role::SecureField, "Password", true);
    for e in [
        entry(
            r#"{"act":"type","target":{"id":1},"text":"secret message body"}"#,
            Some(&field),
            AuditResult::Done,
        ),
        entry(
            r#"{"act":"type","target":{"id":1},"text":"hunter2"}"#,
            Some(&pw),
            AuditResult::Confirmed,
        ),
        entry(r#"{"act":"key","keys":["x"]}"#, None, AuditResult::Done),
        entry(
            r#"{"act":"say","text":"Your balance is 1234"}"#,
            None,
            AuditResult::Done,
        ),
        entry(
            r#"{"act":"done","summary":"Sent the contract to Priya"}"#,
            None,
            AuditResult::Done,
        ),
    ] {
        log.record(&e).unwrap();
    }
    let all: String = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
        .collect();
    for forbidden in [
        "secret message",
        "hunter2",
        "Password",
        "field value",
        "\"x\"",
        "1234",
        "Priya",
        "contract",
    ] {
        assert!(!all.contains(forbidden), "audit log leaked {forbidden:?}");
    }
    assert!(all.contains("\"target_label\":\"To\""));
}

#[test]
fn shortcuts_only_with_modifiers() {
    let e = entry(
        r#"{"act":"key","keys":["Ctrl","S"]}"#,
        None,
        AuditResult::Done,
    );
    assert_eq!(e.shortcut.as_deref(), Some("ctrl+s"));
    let e = entry(r#"{"act":"key","keys":["enter"]}"#, None, AuditResult::Done);
    assert_eq!(e.shortcut, None);
    let e = entry(
        r#"{"act":"open","app":"Calculator"}"#,
        None,
        AuditResult::Done,
    );
    assert_eq!(e.opened.as_deref(), Some("Calculator"));
}

#[test]
fn read_filter_export_delete() {
    let dir = tempfile::tempdir().unwrap();
    let log = AuditLog::new(dir.path().join("audit"));
    assert!(log.read(&AuditFilter::default()).unwrap().is_empty());
    let mut a = entry(
        r#"{"act":"click","target":{"id":1}}"#,
        None,
        AuditResult::Done,
    );
    a.at_ms = 1_700_000_000_000;
    let mut b = entry(
        r#"{"act":"click","target":{"id":1}}"#,
        None,
        AuditResult::Denied {
            reason: "outside private window".into(),
        },
    );
    b.at_ms = 1_700_000_100_000;
    b.app = Some("app.browser".into());
    log.record(&b).unwrap();
    log.record(&a).unwrap();
    let all = log.read(&AuditFilter::default()).unwrap();
    assert_eq!(all, vec![a.clone(), b.clone()]);
    let denied = log
        .read(&AuditFilter {
            result: Some("denied".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(denied, vec![b.clone()]);
    let mail = log
        .read(&AuditFilter {
            app: Some("app.mail".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(mail, vec![a.clone()]);
    let since = log
        .read(&AuditFilter {
            since_ms: Some(1_700_000_050_000),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(since, vec![b]);
    let out = dir.path().join("export.json");
    assert_eq!(log.export(&AuditFilter::default(), &out).unwrap(), 2);
    assert!(std::fs::read_to_string(&out).unwrap().starts_with('['));
    log.delete_all().unwrap();
    assert!(log.read(&AuditFilter::default()).unwrap().is_empty());
}

#[test]
fn prune_removes_old_days() {
    let dir = tempfile::tempdir().unwrap();
    let log = AuditLog::new(dir.path());
    let day = MS_PER_DAY;
    let now = 1_700_000_000_000u64;
    for age in [0u64, 10, 31, 90] {
        let mut e = entry(
            r#"{"act":"click","target":{"id":1}}"#,
            None,
            AuditResult::Done,
        );
        e.at_ms = now - age * day;
        log.record(&e).unwrap();
    }
    assert_eq!(log.prune(30, now).unwrap(), 2);
    assert_eq!(log.read(&AuditFilter::default()).unwrap().len(), 2);
}

#[test]
fn dates() {
    assert_eq!(civil_from_days(0), (1970, 1, 1));
    assert_eq!(civil_from_days(19_723), (2024, 1, 1));
    assert_eq!(civil_from_days(20_804), (2026, 12, 17));
    assert_eq!(file_name(0), "audit-1970-01-01.jsonl");
}

#[test]
fn corrupt_lines_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let log = AuditLog::new(dir.path());
    let e = entry(
        r#"{"act":"click","target":{"id":1}}"#,
        None,
        AuditResult::Done,
    );
    log.record(&e).unwrap();
    let f = dir.path().join(file_name(e.at_ms));
    let mut text = std::fs::read_to_string(&f).unwrap();
    text.push_str("{not json\n");
    std::fs::write(&f, text).unwrap();
    assert_eq!(log.read(&AuditFilter::default()).unwrap().len(), 1);
}
