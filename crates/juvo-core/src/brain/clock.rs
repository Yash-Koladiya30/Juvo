//! Per-action latency clocks (timings only — never content) and a summary
//! used by `juvo replay` / the bench suite to check SPEC §9 targets.

use std::fs;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::time::Instant;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ActionTiming {
    /// click, type, key, scroll, open, wait, say, done (or `instant`).
    pub kind: String,
    /// Position among the actions carried out in this turn, from 0.
    pub step: u32,
    /// Reading the screen at the start of the turn.
    pub observe_ms: f64,
    /// Planning time until this action's line was complete, without the time
    /// spent carrying out the turn's earlier actions.
    pub line_ms: f64,
    /// Guard and risk checks. The user's time on a confirm card is left out.
    pub guard_ms: f64,
    /// Carrying it out, including the look just before and the Focus Halo.
    pub execute_ms: f64,
    /// Waiting for the effect to show on screen (0 when not checked).
    pub effect_ms: f64,
}

/// Milliseconds since `start`.
pub fn ms_since(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

impl ActionTiming {
    /// Turn start to the action being carried out. For the first action this
    /// is the delay the user feels.
    pub fn to_action_ms(&self) -> f64 {
        self.observe_ms + self.line_ms + self.guard_ms + self.execute_ms
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Percentiles {
    pub p50: f64,
    pub p95: f64,
    pub max: f64,
}

/// Median, 95th percentile and maximum; zeros when empty.
pub fn percentiles(mut v: Vec<f64>) -> Percentiles {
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

/// Summarises timings. `first_action` covers the first planned action of each
/// turn, which is SPEC's "<1.5 s" target; `instant` is the "<50 ms" one.
pub fn summarize(timings: &[ActionTiming]) -> TimingSummary {
    let planned: Vec<&ActionTiming> = timings.iter().filter(|t| t.kind != "instant").collect();
    TimingSummary {
        count: timings.len(),
        first_action: percentiles(
            planned
                .iter()
                .filter(|t| t.step == 0)
                .map(|t| t.to_action_ms())
                .collect(),
        ),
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

    fn t(kind: &str, step: u32, line: f64, exec: f64) -> ActionTiming {
        ActionTiming {
            kind: kind.into(),
            step,
            observe_ms: 100.0,
            line_ms: line,
            guard_ms: 0.1,
            execute_ms: exec,
            effect_ms: 0.0,
        }
    }

    #[test]
    fn first_action_per_turn() {
        // Two turns (the second plans more slowly), plus an instant intent.
        let ts = vec![
            t("click", 0, 800.0, 20.0),
            t("type", 1, 900.0, 30.0),
            t("click", 0, 1200.0, 10.0),
            t("instant", 0, 0.0, 5.0),
        ];
        let s = summarize(&ts);
        assert_eq!(s.count, 4);
        // Firsts are 920.1 (turn 1) and 1310.1 (turn 2); never the 2nd step.
        assert_eq!(s.first_action.max, 1310.1);
        assert_eq!(s.first_action.p50, 1310.1);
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
        log.append(&t("click", 0, 1.0, 2.0)).unwrap();
        assert_eq!(log.read().unwrap(), vec![t("click", 0, 1.0, 2.0)]);
        let raw = std::fs::read_to_string(dir.path().join("timings.jsonl")).unwrap();
        assert!(!raw.contains("text") && !raw.contains("target"));
    }
}
