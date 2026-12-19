//! Juvo actions: what the planner (or a Skill, or an instant intent) asks
//! Juvo to do, one JSON object per line (SPEC §5.5.2).
//!
//! Parsing is strict: unknown fields, unknown verbs and out-of-range values
//! are rejected. Whether an action is *allowed* is decided later by `guard`.

use serde::{Deserialize, Serialize};

use crate::platform::{Key, ScrollDirection};

pub const MAX_TEXT_CHARS: usize = 2000;
pub const MAX_WHY_CHARS: usize = 200;
pub const MAX_SAY_CHARS: usize = 500;
pub const MAX_WAIT_MS: u32 = 30_000;
pub const MAX_SCROLL_AMOUNT: u32 = 20;
pub const MAX_LINE_BYTES: usize = 16 * 1024;

/// What an action points at.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
#[serde(try_from = "RawTarget")]
pub enum Target {
    /// A numbered element from the current snapshot (preferred).
    Element { id: u32 },
    /// Desktop coordinates. Fallback only; guard allows it only in Autopilot.
    Point { x: f64, y: f64 },
}

/// What a `wait` waits for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
#[serde(try_from = "RawWait")]
pub enum WaitUntil {
    /// An element whose rendered line contains this text appears.
    Element { element: String },
    /// A fixed delay.
    Delay { ms: u32 },
}

/// Strict wire form of [`Target`]: exactly `{id}` or `{x, y}`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTarget {
    id: Option<u32>,
    x: Option<f64>,
    y: Option<f64>,
}

impl TryFrom<RawTarget> for Target {
    type Error = &'static str;
    fn try_from(r: RawTarget) -> Result<Self, Self::Error> {
        match (r.id, r.x, r.y) {
            (Some(id), None, None) => Ok(Target::Element { id }),
            (None, Some(x), Some(y)) => Ok(Target::Point { x, y }),
            _ => Err("target must be {id} or {x, y}"),
        }
    }
}

/// Strict wire form of [`WaitUntil`]: exactly `{element}` or `{ms}`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWait {
    element: Option<String>,
    ms: Option<u32>,
}

impl TryFrom<RawWait> for WaitUntil {
    type Error = &'static str;
    fn try_from(r: RawWait) -> Result<Self, Self::Error> {
        match (r.element, r.ms) {
            (Some(element), None) => Ok(WaitUntil::Element { element }),
            (None, Some(ms)) => Ok(WaitUntil::Delay { ms }),
            _ => Err("until must be {element} or {ms}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "act", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Click {
        target: Target,
        #[serde(default)]
        why: Option<String>,
    },
    Type {
        /// Element to type into; the focused element when absent.
        #[serde(default)]
        target: Option<Target>,
        text: String,
        #[serde(default)]
        why: Option<String>,
    },
    Key {
        keys: Vec<String>,
        #[serde(default)]
        why: Option<String>,
    },
    Scroll {
        #[serde(default)]
        target: Option<Target>,
        direction: ScrollDirection,
        #[serde(default = "default_scroll")]
        amount: u32,
        #[serde(default)]
        why: Option<String>,
    },
    Open {
        app: String,
        #[serde(default)]
        why: Option<String>,
    },
    /// Asks a running app to quit, as its own Quit command would.
    Quit {
        app: String,
        #[serde(default)]
        why: Option<String>,
    },
    Wait {
        until: WaitUntil,
        #[serde(default = "default_wait_timeout")]
        timeout_ms: u32,
        #[serde(default)]
        why: Option<String>,
    },
    Say {
        text: String,
    },
    Done {
        summary: String,
    },
}

fn default_scroll() -> u32 {
    3
}

fn default_wait_timeout() -> u32 {
    5000
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ActionError {
    #[error("line is too long")]
    TooLong,
    #[error("not a valid action: {0}")]
    Syntax(String),
    #[error("{field}: {problem}")]
    Invalid {
        field: &'static str,
        problem: String,
    },
    #[error("unknown key {0:?}")]
    UnknownKey(String),
}

fn invalid(field: &'static str, problem: impl Into<String>) -> ActionError {
    ActionError::Invalid {
        field,
        problem: problem.into(),
    }
}

fn check_len(field: &'static str, s: &str, max: usize) -> Result<(), ActionError> {
    if s.chars().count() > max {
        return Err(invalid(field, format!("longer than {max} characters")));
    }
    Ok(())
}

fn check_target(t: &Target) -> Result<(), ActionError> {
    match t {
        Target::Element { id: 0 } => Err(invalid("target", "element ids start at 1")),
        Target::Point { x, y } if !(x.is_finite() && y.is_finite()) => {
            Err(invalid("target", "coordinates must be finite"))
        }
        _ => Ok(()),
    }
}

/// Parses a platform-neutral key name (`ctrl`, `cmd`, `enter`, `f5`, `s`…).
pub fn parse_key(name: &str) -> Result<Key, ActionError> {
    let lower = name.trim().to_ascii_lowercase();
    let key = match lower.as_str() {
        "ctrl" | "control" => Key::Ctrl,
        "cmd" | "command" | "meta" | "win" | "super" => Key::Meta,
        "alt" | "option" | "opt" => Key::Alt,
        "shift" => Key::Shift,
        "enter" | "return" => Key::Enter,
        "esc" | "escape" => Key::Escape,
        "tab" => Key::Tab,
        "space" => Key::Space,
        "backspace" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" | "page_up" => Key::PageUp,
        "pagedown" | "page_down" => Key::PageDown,
        _ => {
            let mut chars = lower.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii_graphic() => Key::Char(c),
                _ => match lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
                    Some(n) if (1..=24).contains(&n) => Key::F(n),
                    _ => return Err(ActionError::UnknownKey(name.to_owned())),
                },
            }
        }
    };
    Ok(key)
}

/// Parses a chord: modifiers first, exactly one non-modifier key last.
pub fn parse_chord(names: &[String]) -> Result<Vec<Key>, ActionError> {
    if names.is_empty() || names.len() > 5 {
        return Err(invalid("keys", "needs 1 to 5 keys"));
    }
    let keys = names
        .iter()
        .map(|n| parse_key(n))
        .collect::<Result<Vec<_>, _>>()?;
    let (last, mods) = keys.split_last().expect("non-empty");
    if last.is_modifier() || mods.iter().any(|k| !k.is_modifier()) {
        return Err(invalid(
            "keys",
            "modifiers first, then exactly one other key",
        ));
    }
    let mut seen = mods.to_vec();
    seen.sort_by_key(|k| format!("{k:?}"));
    seen.dedup();
    if seen.len() != mods.len() {
        return Err(invalid("keys", "repeated modifier"));
    }
    Ok(keys)
}

impl Action {
    /// Checks ranges and lengths that serde cannot express.
    pub fn validate(&self) -> Result<(), ActionError> {
        let why = match self {
            Action::Click { target, why } => {
                check_target(target)?;
                why
            }
            Action::Type { target, text, why } => {
                if let Some(t) = target {
                    check_target(t)?;
                }
                if text.is_empty() {
                    return Err(invalid("text", "is empty"));
                }
                check_len("text", text, MAX_TEXT_CHARS)?;
                why
            }
            Action::Key { keys, why } => {
                parse_chord(keys)?;
                why
            }
            Action::Scroll {
                target,
                amount,
                why,
                ..
            } => {
                if let Some(t) = target {
                    check_target(t)?;
                }
                if !(1..=MAX_SCROLL_AMOUNT).contains(amount) {
                    return Err(invalid(
                        "amount",
                        format!("must be 1 to {MAX_SCROLL_AMOUNT}"),
                    ));
                }
                why
            }
            Action::Open { app, why } | Action::Quit { app, why } => {
                if app.trim().is_empty() {
                    return Err(invalid("app", "is empty"));
                }
                check_len("app", app, 200)?;
                why
            }
            Action::Wait {
                until,
                timeout_ms,
                why,
            } => {
                match until {
                    WaitUntil::Delay { ms } if *ms > MAX_WAIT_MS => {
                        return Err(invalid("until.ms", format!("at most {MAX_WAIT_MS}")))
                    }
                    WaitUntil::Element { element } if element.trim().is_empty() => {
                        return Err(invalid("until.element", "is empty"))
                    }
                    _ => {}
                }
                if *timeout_ms == 0 || *timeout_ms > MAX_WAIT_MS {
                    return Err(invalid("timeout_ms", format!("must be 1 to {MAX_WAIT_MS}")));
                }
                why
            }
            Action::Say { text } => {
                check_len("text", text, MAX_SAY_CHARS)?;
                return Ok(());
            }
            Action::Done { summary } => {
                check_len("summary", summary, MAX_SAY_CHARS)?;
                return Ok(());
            }
        };
        if let Some(w) = why {
            check_len("why", w, MAX_WHY_CHARS)?;
        }
        Ok(())
    }

    /// Whether this action can change something in another app.
    pub fn is_mutating(&self) -> bool {
        matches!(
            self,
            Action::Click { .. }
                | Action::Type { .. }
                | Action::Key { .. }
                | Action::Open { .. }
                | Action::Quit { .. }
        )
    }

    /// The action's verb as written in the action format.
    pub fn kind(&self) -> &'static str {
        match self {
            Action::Click { .. } => "click",
            Action::Type { .. } => "type",
            Action::Key { .. } => "key",
            Action::Scroll { .. } => "scroll",
            Action::Open { .. } => "open",
            Action::Quit { .. } => "quit",
            Action::Wait { .. } => "wait",
            Action::Say { .. } => "say",
            Action::Done { .. } => "done",
        }
    }

    pub fn target(&self) -> Option<Target> {
        match self {
            Action::Click { target, .. } => Some(*target),
            Action::Type { target, .. } | Action::Scroll { target, .. } => *target,
            _ => None,
        }
    }

    /// Short reason shown in the Juvo Bar.
    pub fn why(&self) -> Option<&str> {
        match self {
            Action::Click { why, .. }
            | Action::Type { why, .. }
            | Action::Key { why, .. }
            | Action::Scroll { why, .. }
            | Action::Open { why, .. }
            | Action::Quit { why, .. }
            | Action::Wait { why, .. } => why.as_deref(),
            Action::Say { .. } | Action::Done { .. } => None,
        }
    }
}

/// Parses and validates one line.
pub fn parse_action_line(line: &str) -> Result<Action, ActionError> {
    if line.len() > MAX_LINE_BYTES {
        return Err(ActionError::TooLong);
    }
    let action: Action =
        serde_json::from_str(line.trim()).map_err(|e| ActionError::Syntax(syntax_message(&e)))?;
    action.validate()?;
    Ok(action)
}

/// serde messages can quote input; keep only the category and position.
fn syntax_message(e: &serde_json::Error) -> String {
    use serde_json::error::Category;
    let kind = match e.classify() {
        Category::Io => "io error",
        Category::Syntax => "malformed JSON",
        Category::Data => "unexpected fields or values",
        Category::Eof => "incomplete JSON",
    };
    format!("{kind} at column {}", e.column())
}

/// Splits a streamed planner response into complete lines as they arrive.
/// Blank lines and Markdown code fences are skipped.
#[derive(Debug, Default)]
pub struct LineBuffer {
    pending: String,
}

impl LineBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a chunk and returns every line completed by it.
    pub fn push(&mut self, chunk: &str) -> Vec<String> {
        self.pending.push_str(chunk);
        let mut out = Vec::new();
        while let Some(i) = self.pending.find('\n') {
            let line: String = self.pending.drain(..=i).collect();
            if let Some(l) = Self::keep(&line) {
                out.push(l);
            }
        }
        if self.pending.len() > MAX_LINE_BYTES {
            // Runaway line without a newline: hand it over so it fails as TooLong.
            out.push(std::mem::take(&mut self.pending));
        }
        out
    }

    /// Returns the final line when the stream ends without a newline.
    pub fn finish(&mut self) -> Option<String> {
        let rest = std::mem::take(&mut self.pending);
        Self::keep(&rest)
    }

    fn keep(line: &str) -> Option<String> {
        let t = line.trim();
        (!t.is_empty() && !t.starts_with("```")).then(|| t.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(line: &str) -> Action {
        parse_action_line(line).unwrap_or_else(|e| panic!("{line}: {e}"))
    }

    fn err(line: &str) -> ActionError {
        parse_action_line(line).expect_err(line)
    }

    #[test]
    fn parses_every_verb() {
        assert_eq!(
            ok(r#"{"act":"click","target":{"id":14},"why":"open attach dialog"}"#),
            Action::Click {
                target: Target::Element { id: 14 },
                why: Some("open attach dialog".into())
            }
        );
        assert!(matches!(
            ok(r#"{"act":"type","target":{"id":13},"text":"Q3 numbers"}"#),
            Action::Type { .. }
        ));
        assert!(matches!(
            ok(r#"{"act":"type","text":"hello"}"#),
            Action::Type { target: None, .. }
        ));
        assert!(matches!(
            ok(r#"{"act":"key","keys":["ctrl","s"]}"#),
            Action::Key { .. }
        ));
        assert_eq!(
            ok(r#"{"act":"scroll","target":{"id":7},"direction":"down"}"#),
            Action::Scroll {
                target: Some(Target::Element { id: 7 }),
                direction: ScrollDirection::Down,
                amount: 3,
                why: None
            }
        );
        assert!(matches!(
            ok(r#"{"act":"open","app":"Calculator"}"#),
            Action::Open { .. }
        ));
        assert!(matches!(
            ok(r#"{"act":"quit","app":"Calculator"}"#),
            Action::Quit { .. }
        ));
        assert!(parse_action_line(r#"{"act":"quit","app":" "}"#).is_err());
        assert!(matches!(
            ok(r#"{"act":"wait","until":{"element":"button \"Done\""},"timeout_ms":5000}"#),
            Action::Wait {
                until: WaitUntil::Element { .. },
                ..
            }
        ));
        assert!(matches!(
            ok(r#"{"act":"wait","until":{"ms":500}}"#),
            Action::Wait {
                timeout_ms: 5000,
                ..
            }
        ));
        assert!(matches!(
            ok(r#"{"act":"say","text":"Not found."}"#),
            Action::Say { .. }
        ));
        assert!(matches!(
            ok(r#"{"act":"done","summary":"Sent."}"#),
            Action::Done { .. }
        ));
        assert_eq!(
            ok(r#"{"act":"click","target":{"x":10.5,"y":20}}"#).target(),
            Some(Target::Point { x: 10.5, y: 20.0 })
        );
    }

    #[test]
    fn rejects_unknown_verbs_and_fields() {
        assert!(matches!(
            err(r#"{"act":"drag","target":{"id":1}}"#),
            ActionError::Syntax(_)
        ));
        assert!(matches!(
            err(r#"{"act":"click","target":{"id":1},"force":true}"#),
            ActionError::Syntax(_)
        ));
        assert!(matches!(
            err(r#"{"act":"click","target":{"id":1,"x":3}}"#),
            ActionError::Syntax(_)
        ));
        assert!(matches!(err(r#"{"act":"click"}"#), ActionError::Syntax(_)));
        assert!(matches!(err("click 10 20"), ActionError::Syntax(_)));
    }

    #[test]
    fn syntax_errors_do_not_echo_input() {
        let ActionError::Syntax(msg) = err(r#"{"act":"type","text":"my secret","oops":1}"#) else {
            panic!()
        };
        assert!(!msg.contains("secret"));
    }

    #[test]
    fn enforces_ranges() {
        assert!(matches!(
            err(r#"{"act":"click","target":{"id":0}}"#),
            ActionError::Invalid {
                field: "target",
                ..
            }
        ));
        assert!(matches!(
            err(r#"{"act":"type","text":""}"#),
            ActionError::Invalid { field: "text", .. }
        ));
        let long = format!(
            r#"{{"act":"type","text":"{}"}}"#,
            "a".repeat(MAX_TEXT_CHARS + 1)
        );
        assert!(matches!(
            err(&long),
            ActionError::Invalid { field: "text", .. }
        ));
        assert!(matches!(
            err(r#"{"act":"scroll","direction":"up","amount":0}"#),
            ActionError::Invalid {
                field: "amount",
                ..
            }
        ));
        assert!(matches!(
            err(r#"{"act":"wait","until":{"ms":60000}}"#),
            ActionError::Invalid { .. }
        ));
        assert!(matches!(
            err(r#"{"act":"open","app":"  "}"#),
            ActionError::Invalid { field: "app", .. }
        ));
        let long_line = format!(r#"{{"act":"say","text":"{}"}}"#, "a".repeat(MAX_LINE_BYTES));
        assert_eq!(err(&long_line), ActionError::TooLong);
    }

    #[test]
    fn chords() {
        assert_eq!(
            parse_chord(&["Ctrl".into(), "S".into()]).unwrap(),
            vec![Key::Ctrl, Key::Char('s')]
        );
        assert_eq!(
            parse_chord(&["cmd".into(), "shift".into(), "f5".into()]).unwrap(),
            vec![Key::Meta, Key::Shift, Key::F(5)]
        );
        assert_eq!(parse_chord(&["enter".into()]).unwrap(), vec![Key::Enter]);
        assert!(parse_chord(&[]).is_err());
        assert!(parse_chord(&["ctrl".into()]).is_err());
        assert!(parse_chord(&["s".into(), "ctrl".into()]).is_err());
        assert!(parse_chord(&["a".into(), "b".into()]).is_err());
        assert!(parse_chord(&["ctrl".into(), "ctrl".into(), "c".into()]).is_err());
        assert!(matches!(
            parse_chord(&["hyper".into(), "x".into()]),
            Err(ActionError::UnknownKey(_))
        ));
    }

    #[test]
    fn helpers() {
        assert!(ok(r#"{"act":"click","target":{"id":1}}"#).is_mutating());
        assert!(!ok(r#"{"act":"scroll","direction":"up"}"#).is_mutating());
        assert_eq!(
            ok(r#"{"act":"open","app":"Mail","why":"compose"}"#).why(),
            Some("compose")
        );
    }

    #[test]
    fn line_buffer_handles_chunks_and_fences() {
        let mut b = LineBuffer::new();
        assert!(b.push("```json\n{\"act\":\"cli").is_empty());
        let lines = b.push("ck\",\"target\":{\"id\":1}}\n\n{\"act\":\"done\",");
        assert_eq!(lines, vec![r#"{"act":"click","target":{"id":1}}"#]);
        assert!(b.push("\"summary\":\"ok\"}").is_empty());
        assert_eq!(
            b.finish().as_deref(),
            Some(r#"{"act":"done","summary":"ok"}"#)
        );
        assert_eq!(b.finish(), None);
        let mut b = LineBuffer::new();
        assert_eq!(b.push("```\n"), Vec::<String>::new());
    }

    #[test]
    fn line_buffer_flushes_runaway_lines() {
        let mut b = LineBuffer::new();
        let out = b.push(&"x".repeat(MAX_LINE_BYTES + 1));
        assert_eq!(out.len(), 1);
        assert_eq!(parse_action_line(&out[0]), Err(ActionError::TooLong));
    }
}
