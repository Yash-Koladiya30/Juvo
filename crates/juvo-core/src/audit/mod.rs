//! Local audit log the user can view, export and delete (SPEC §6.3).
//!
//! Entries record what kind of action happened, where, and how it ended.
//! By construction they never hold typed text, which key characters were
//! pressed, what Juvo said, task summaries, screen content or audio.

use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::action::{parse_chord, Action};
use crate::eyes::NumberedElement;
use crate::mode::Mode;

const MAX_LABEL_CHARS: usize = 60;
const MS_PER_DAY: u64 = 86_400_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditResult {
    Done,
    Denied { reason: String },
    Failed { reason: String },
    Confirmed,
    Cancelled,
}

impl AuditResult {
    fn name(&self) -> &'static str {
        match self {
            AuditResult::Done => "done",
            AuditResult::Denied { .. } => "denied",
            AuditResult::Failed { .. } => "failed",
            AuditResult::Confirmed => "confirmed",
            AuditResult::Cancelled => "cancelled",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntry {
    /// Unix time in milliseconds.
    pub at_ms: u64,
    pub app: Option<String>,
    pub mode: Mode,
    /// click, type, key, scroll, open, quit, wait, say or done.
    pub action: String,
    /// Only chords with a modifier (e.g. `ctrl+s`); never single characters.
    pub shortcut: Option<String>,
    /// The app opened or asked to quit, for `open` and `quit`.
    pub opened: Option<String>,
    pub target_role: Option<String>,
    /// Control label, capped. Never a field's value.
    pub target_label: Option<String>,
    /// accessibility, targeted, raw, app or internal.
    pub via: Option<String>,
    pub result: AuditResult,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn cap(s: &str) -> String {
    let flat: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let flat = flat.trim();
    match flat.char_indices().nth(MAX_LABEL_CHARS) {
        Some((i, _)) => format!("{}…", &flat[..i]),
        None => flat.to_owned(),
    }
}

impl AuditEntry {
    /// Builds an entry from an action without copying any content from it.
    pub fn for_action(
        action: &Action,
        target: Option<&NumberedElement>,
        app: Option<&str>,
        mode: Mode,
        via: Option<&str>,
        result: AuditResult,
    ) -> Self {
        let (name, shortcut, opened) = match action {
            Action::Click { .. } => ("click", None, None),
            Action::Type { .. } => ("type", None, None),
            Action::Key { keys, .. } => {
                let shortcut = parse_chord(keys).ok().filter(|k| k.len() > 1).map(|_| {
                    keys.iter()
                        .map(|k| k.to_ascii_lowercase())
                        .collect::<Vec<_>>()
                        .join("+")
                });
                ("key", shortcut, None)
            }
            Action::Scroll { .. } => ("scroll", None, None),
            Action::Open { app, .. } => ("open", None, Some(cap(app))),
            Action::Quit { app, .. } => ("quit", None, Some(cap(app))),
            Action::Wait { .. } => ("wait", None, None),
            Action::Say { .. } => ("say", None, None),
            Action::Done { .. } => ("done", None, None),
        };
        let secure = target.is_some_and(|t| t.states.secure);
        Self {
            at_ms: now_ms(),
            app: app.map(cap),
            mode,
            action: name.into(),
            shortcut,
            opened,
            target_role: target.map(|t| t.role.label().to_owned()),
            target_label: target
                .filter(|_| !secure)
                .map(|t| cap(&t.name))
                .filter(|s| !s.is_empty()),
            via: via.map(str::to_owned),
            result,
        }
    }
}

/// Which entries to read back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuditFilter {
    pub since_ms: Option<u64>,
    pub until_ms: Option<u64>,
    pub app: Option<String>,
    /// done, denied, failed, confirmed or cancelled.
    pub result: Option<String>,
}

impl AuditFilter {
    fn matches(&self, e: &AuditEntry) -> bool {
        self.since_ms.is_none_or(|t| e.at_ms >= t)
            && self.until_ms.is_none_or(|t| e.at_ms <= t)
            && self
                .app
                .as_ref()
                .is_none_or(|a| e.app.as_deref() == Some(a.as_str()))
            && self.result.as_ref().is_none_or(|r| e.result.name() == r)
    }
}

/// Days since 1970-01-01 → (year, month, day), proleptic Gregorian.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn file_name(at_ms: u64) -> String {
    let (y, m, d) = civil_from_days((at_ms / MS_PER_DAY) as i64);
    format!("audit-{y:04}-{m:02}-{d:02}.jsonl")
}

/// The audit folder: one JSON-lines file per day.
#[derive(Debug, Clone)]
pub struct AuditLog {
    dir: PathBuf,
}

impl AuditLog {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn record(&self, entry: &AuditEntry) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join(file_name(entry.at_ms)))?;
        let line = serde_json::to_string(entry).map_err(io::Error::other)?;
        writeln!(f, "{line}")
    }

    fn files(&self) -> io::Result<Vec<PathBuf>> {
        let mut out = Vec::new();
        match fs::read_dir(&self.dir) {
            Ok(rd) => {
                for e in rd {
                    let p = e?.path();
                    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if name.starts_with("audit-") && name.ends_with(".jsonl") {
                        out.push(p);
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        out.sort();
        Ok(out)
    }

    /// Entries matching the filter, oldest first. Unreadable lines are skipped.
    pub fn read(&self, filter: &AuditFilter) -> io::Result<Vec<AuditEntry>> {
        let mut out = Vec::new();
        for path in self.files()? {
            for line in io::BufReader::new(fs::File::open(path)?).lines() {
                if let Ok(e) = serde_json::from_str::<AuditEntry>(&line?) {
                    if filter.matches(&e) {
                        out.push(e);
                    }
                }
            }
        }
        out.sort_by_key(|e| e.at_ms);
        Ok(out)
    }

    /// Writes matching entries to `path` as a JSON array.
    pub fn export(&self, filter: &AuditFilter, path: &Path) -> io::Result<usize> {
        let entries = self.read(filter)?;
        let json = serde_json::to_string_pretty(&entries).map_err(io::Error::other)?;
        fs::write(path, json)?;
        Ok(entries.len())
    }

    /// Deletes every audit file.
    pub fn delete_all(&self) -> io::Result<()> {
        for p in self.files()? {
            fs::remove_file(p)?;
        }
        Ok(())
    }

    /// Deletes daily files older than `retention_days` before `now_ms`.
    pub fn prune(&self, retention_days: u32, now_ms: u64) -> io::Result<usize> {
        let cutoff = file_name(now_ms.saturating_sub(u64::from(retention_days) * MS_PER_DAY));
        let mut removed = 0;
        for p in self.files()? {
            if p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n < cutoff.as_str())
            {
                fs::remove_file(p)?;
                removed += 1;
            }
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests;
