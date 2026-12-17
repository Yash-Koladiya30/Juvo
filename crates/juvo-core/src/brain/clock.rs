//! Per-action latency clocks (timings only — never content) and a summary
//! used by `juvo replay` / the bench suite to check SPEC §9 targets.

use std::fs;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ActionTiming {
    /// click, type, key, scroll, open, wait, say, done (or `instant`).
    pub kind: String,
    /// Reading the screen at the start of the turn.
    pub observe_ms: f64,
    /// From turn start until this action's line was complete.
    pub line_ms: f64,
    pub guard_ms: f64,
    pub execute_ms: f64,
    /// Waiting for the effect to show on screen (0 when not checked).
    pub effect_ms: f64,
}

impl ActionTiming {
    /// Request (end of speech/typing) to the action being carried out.
    pub fn to_action_ms(&self) -> f64 {
        self.observe_ms + self.line_ms + self.guard_ms + self.execute_ms
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct Percentiles {
    pub p50: f64,
    pub p95: f64,
    pub max: f64,
}

fn percentiles(mut v: Vec<f64>) -> Percentiles {
    if v.is_empty() {
        return Percentiles::default();
    }
    v.sort_by(f64::total_cmp);
    let at = |q: f64| v[(((v.len() - 1) as f64) * q).round() as usize];
    Percentiles {
        p50: at(0.5),
        p95: at(0.95),
        max: v[v.len() - 1],
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct TimingSummary {
    pub count: usize,
    pub first_action: Percentiles,
    pub observe: Percentiles,
    pub execute: Percentiles,
    pub instant: Percentiles,
}

/// Summarises timings. `first_action` uses the first action of each turn
/// (marked by `line_ms` restarting), which is SPEC's "<1.5 s" target.
pub fn summarize(timings: &[ActionTiming]) -> TimingSummary {
    let planned: Vec<&ActionTiming> = timings.iter().filter(|t| t.kind != "instant").collect();
    let mut firsts = Vec::new();
    let mut prev_line = f64::INFINITY;
    for t in &planned {
        if t.line_ms <= prev_line {
            firsts.push(t.to_action_ms());
        }
        prev_line = t.line_ms;
    }
    TimingSummary {
        count: timings.len(),
        first_action: percentiles(firsts),
        observe: percentiles(planned.iter().map(|t| t.observe_ms).collect()),
        execute: percentiles(planned.iter().map(|t| t.execute_ms).collect()),
        instant: percentiles(
            timings
                .iter()
                .filter(|t| t.kind == "instant")
                .map(|t| t.to_action_ms())
                .collect(),
        ),
    }
}

/// Local JSON-lines timing log.
#[derive(Debug, Clone)]
pub struct TimingLog {
    path: PathBuf,
}

impl TimingLog {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn append(&self, t: &ActionTiming) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        writeln!(f, "{}", serde_json::to_string(t).map_err(io::Error::other)?)
    }

    pub fn read(&self) -> io::Result<Vec<ActionTiming>> {
        match fs::File::open(&self.path) {
            Ok(f) => Ok(io::BufReader::new(f)
                .lines()
                .map_while(Result::ok)
                .filter_map(|l| serde_json::from_str(&l).ok())
                .collect()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(kind: &str, line: f64, exec: f64) -> ActionTiming {
        ActionTiming {
            kind: kind.into(),
            observe_ms: 100.0,
            line_ms: line,
            guard_ms: 0.1,
            execute_ms: exec,
            effect_ms: 0.0,
        }
    }

    #[test]
    fn first_action_per_turn() {
        // Two turns: lines at 900, 1200 then 800 (new turn), plus an instant.
        let ts = vec![
            t("click", 900.0, 20.0),
            t("type", 1200.0, 30.0),
            t("click", 800.0, 10.0),
            t("instant", 0.0, 5.0),
        ];
        let s = summarize(&ts);
        assert_eq!(s.count, 4);
        assert_eq!(s.first_action.max, 1020.1);
        // Firsts are 1020.1 (turn 1) and 910.1 (turn 2).
        assert_eq!(s.first_action.p50, 1020.1);
        assert_eq!(s.instant.max, 105.1);
    }

    #[test]
    fn percentiles_basic() {
        let p = percentiles((1..=100).map(f64::from).collect());
        assert_eq!((p.p50, p.p95, p.max), (51.0, 95.0, 100.0));
        assert_eq!(percentiles(vec![]), Percentiles::default());
    }

    #[test]
    fn log_roundtrip_has_no_content_fields() {
        let dir = tempfile::tempdir().unwrap();
        let log = TimingLog::new(dir.path().join("timings.jsonl"));
        assert!(log.read().unwrap().is_empty());
        log.append(&t("click", 1.0, 2.0)).unwrap();
        assert_eq!(log.read().unwrap(), vec![t("click", 1.0, 2.0)]);
        let raw = std::fs::read_to_string(dir.path().join("timings.jsonl")).unwrap();
        assert!(!raw.contains("text") && !raw.contains("target"));
    }
}
