//! Result files and the rule that turns them into per-tier model defaults.
//! Results hold timings and pass/fail only.

use juvo_core::brain::clock::{percentiles, summarize, ActionTiming, Percentiles};
use juvo_core::models::{Manifest, ModelRole};
use juvo_core::settings::HardwareTier;
use serde::{Deserialize, Serialize};

/// Bump when tasks change in a way that makes old results incomparable.
pub const SUITE: &str = "tasks-1";

/// Models this close to the best success rate count as equally good, and the
/// faster one wins. One task is about 4.5 points.
const CLOSE: f64 = 0.05;

/// SPEC §12 and §9.
pub const TARGET_SUCCESS: f64 = 0.80;
pub const TARGET_FIRST_ACTION_MS: f64 = 1500.0;
pub const TARGET_INSTANT_MS: f64 = 50.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskRecord {
    pub id: String,
    pub skill: String,
    pub passed: bool,
    pub result: String,
    pub turns: u32,
    /// From the request to the first action being ready.
    pub first_action_ms: Option<f64>,
    pub total_ms: f64,
    pub prompt_tokens: u32,
    pub output_tokens: u32,
    /// Reading prompts (time to first token), summed over turns.
    pub prompt_ms: f64,
    /// Writing output, summed over turns.
    pub output_ms: f64,
    #[serde(skip)]
    pub timings: Vec<ActionTiming>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Machine {
    pub os: String,
    pub arch: String,
    pub ram_gb: f64,
    pub gpus: Vec<String>,
    pub logical_cpus: u32,
    pub tier: HardwareTier,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunReport {
    pub suite: String,
    pub model: String,
    pub juvo_version: String,
    pub recorded_unix: u64,
    pub machine: Machine,
    pub passed: usize,
    pub total: usize,
    pub success_rate: f64,
    pub first_action_ms: Percentiles,
    pub prompt_tokens_per_second: f64,
    pub output_tokens_per_second: f64,
    pub load_ms: f64,
    pub peak_memory_mb: Option<f64>,
    pub tasks: Vec<TaskRecord>,
}

fn per_second(tokens: u32, ms: f64) -> f64 {
    if ms > 0.0 {
        f64::from(tokens) / (ms / 1000.0)
    } else {
        0.0
    }
}

impl RunReport {
    pub fn new(
        model: &str,
        machine: Machine,
        load_ms: f64,
        peak_memory_bytes: Option<u64>,
        tasks: Vec<TaskRecord>,
    ) -> Self {
        let passed = tasks.iter().filter(|t| t.passed).count();
        let sum = |f: fn(&TaskRecord) -> f64| tasks.iter().map(f).sum::<f64>();
        let (prompt_ms, output_ms) = (sum(|t| t.prompt_ms), sum(|t| t.output_ms));
        Self {
            suite: SUITE.into(),
            model: model.into(),
            juvo_version: juvo_core::app_info().version.into(),
            recorded_unix: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            machine,
            passed,
            total: tasks.len(),
            success_rate: if tasks.is_empty() {
                0.0
            } else {
                passed as f64 / tasks.len() as f64
            },
            first_action_ms: percentiles(tasks.iter().filter_map(|t| t.first_action_ms).collect()),
            prompt_tokens_per_second: per_second(
                tasks.iter().map(|t| t.prompt_tokens).sum(),
                prompt_ms,
            ),
            output_tokens_per_second: per_second(
                tasks.iter().map(|t| t.output_tokens).sum(),
                output_ms,
            ),
            load_ms,
            peak_memory_mb: peak_memory_bytes.map(|b| (b as f64 / 1e6).round()),
            tasks,
        }
    }

    /// Text summary for the terminal.
    pub fn render(&self) -> String {
        let mut out = String::new();
        for t in &self.tasks {
            out.push_str(&format!(
                "{} {:<24} {:<10} {:>2} turns {:>7.0} ms  {}\n",
                if t.passed { "pass" } else { "FAIL" },
                t.id,
                t.skill,
                t.turns,
                t.total_ms,
                if t.passed { "" } else { &t.result }
            ));
        }
        let mut skills: Vec<&str> = self.tasks.iter().map(|t| t.skill.as_str()).collect();
        skills.sort_unstable();
        skills.dedup();
        for s in skills {
            let of: Vec<_> = self.tasks.iter().filter(|t| t.skill == s).collect();
            let ok = of.iter().filter(|t| t.passed).count();
            out.push_str(&format!("  {s}: {ok}/{}\n", of.len()));
        }
        let mark = |ok: bool| if ok { "meets" } else { "misses" };
        out.push_str(&format!(
            "\n{} on {:?} ({:.0} GB)\n\
             success       {}/{} = {:.0} %  ({} the {:.0} % target)\n\
             first action  p50 {:.0} ms, p95 {:.0} ms  ({} the {:.0} ms target)\n\
             speed         {:.0} prompt tok/s, {:.0} output tok/s\n\
             load          {:.0} ms\n\
             peak memory   {}\n",
            self.model,
            self.machine.tier,
            self.machine.ram_gb,
            self.passed,
            self.total,
            self.success_rate * 100.0,
            mark(self.success_rate >= TARGET_SUCCESS),
            TARGET_SUCCESS * 100.0,
            self.first_action_ms.p50,
            self.first_action_ms.p95,
            mark(self.first_action_ms.p50 <= TARGET_FIRST_ACTION_MS),
            TARGET_FIRST_ACTION_MS,
            self.prompt_tokens_per_second,
            self.output_tokens_per_second,
            self.load_ms,
            self.peak_memory_mb
                .map_or("unknown".into(), |m| format!("{m:.0} MB")),
        ));
        out
    }
}

/// Summary of a timing log (`juvo-bench replay`).
pub fn render_timings(timings: &[ActionTiming]) -> String {
    let s = summarize(timings);
    let row = |name: &str, p: &Percentiles, target: Option<f64>| {
        let verdict = match target {
            Some(t) if p.max == 0.0 => format!("  target {t:.0} ms, no data"),
            Some(t) if p.p50 <= t => format!("  meets the {t:.0} ms target"),
            Some(t) => format!("  misses the {t:.0} ms target"),
            None => String::new(),
        };
        format!(
            "{name:<14} p50 {:>8.1}  p95 {:>8.1}  max {:>8.1} ms{verdict}\n",
            p.p50, p.p95, p.max
        )
    };
    let mut out = format!("{} actions\n", s.count);
    out.push_str(&row(
        "first action",
        &s.first_action,
        Some(TARGET_FIRST_ACTION_MS),
    ));
    out.push_str(&row("instant", &s.instant, Some(TARGET_INSTANT_MS)));
    out.push_str(&row("read screen", &s.observe, None));
    out.push_str(&row("carry out", &s.execute, None));
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub tier: HardwareTier,
    pub model: String,
    pub success_rate: f64,
    pub first_action_p50: f64,
}

/// Picks the default planner for every tier that has measurements taken on
/// that tier's hardware. Other tiers are left alone: results from one class
/// of machine say nothing about latency or memory on another.
pub fn pick(manifest: &Manifest, reports: &[RunReport]) -> Vec<Choice> {
    let mut choices = Vec::new();
    for tier in [HardwareTier::T1, HardwareTier::T2, HardwareTier::T3] {
        let eligible: Vec<&RunReport> = reports
            .iter()
            .filter(|r| r.suite == SUITE && r.machine.tier == tier && r.passed > 0)
            .filter(|r| {
                manifest
                    .get(&r.model)
                    .is_some_and(|m| m.role == ModelRole::Planner && m.tiers.contains(&tier))
            })
            .collect();
        let best = eligible.iter().map(|r| r.success_rate).fold(0.0, f64::max);
        let winner = eligible
            .into_iter()
            .filter(|r| r.success_rate >= best - CLOSE)
            .min_by(|a, b| a.first_action_ms.p50.total_cmp(&b.first_action_ms.p50));
        if let Some(r) = winner {
            choices.push(Choice {
                tier,
                model: r.model.clone(),
                success_rate: r.success_rate,
                first_action_p50: r.first_action_ms.p50,
            });
        }
    }
    choices
}

/// Writes the choices into the manifest's `default_for` lists.
pub fn apply(manifest: &mut Manifest, choices: &[Choice]) {
    for c in choices {
        for m in &mut manifest.models {
            if m.role != ModelRole::Planner {
                continue;
            }
            m.default_for.retain(|t| *t != c.tier);
            if m.id == c.model {
                m.default_for.push(c.tier);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(model: &str, tier: HardwareTier, passed: usize, first: f64) -> RunReport {
        let tasks = (0..20)
            .map(|i| TaskRecord {
                id: format!("t{i}"),
                skill: "single".into(),
                passed: i < passed,
                result: "done".into(),
                turns: 1,
                first_action_ms: Some(first),
                total_ms: first,
                prompt_tokens: 100,
                output_tokens: 10,
                prompt_ms: 1000.0,
                output_ms: 100.0,
                timings: Vec::new(),
            })
            .collect();
        let machine = Machine {
            os: "macos".into(),
            arch: "aarch64".into(),
            ram_gb: 8.0,
            gpus: vec![],
            logical_cpus: 8,
            tier,
        };
        RunReport::new(model, machine, 10.0, Some(1_000_000), tasks)
    }

    fn manifest() -> Manifest {
        Manifest::bundled().unwrap()
    }

    #[test]
    fn report_adds_up() {
        let r = report("m", HardwareTier::T1, 15, 900.0);
        assert_eq!((r.passed, r.total), (15, 20));
        assert_eq!(r.success_rate, 0.75);
        assert_eq!(r.first_action_ms.p50, 900.0);
        assert_eq!(r.prompt_tokens_per_second, 100.0);
        assert_eq!(r.output_tokens_per_second, 100.0);
        let text = r.render();
        assert!(text.contains("misses the 80 % target"), "{text}");
        assert!(text.contains("meets the 1500 ms target"), "{text}");
    }

    #[test]
    fn better_success_wins_and_speed_breaks_near_ties() {
        let m = manifest();
        let t1 = HardwareTier::T1;
        // Clearly better beats faster.
        let c = pick(
            &m,
            &[
                report("qwen3.5-0.8b-q4", t1, 10, 300.0),
                report("qwen3.5-2b-q4", t1, 17, 1200.0),
            ],
        );
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].model, "qwen3.5-2b-q4");
        // One task apart counts as a tie, so the faster one wins.
        let c = pick(
            &m,
            &[
                report("qwen3.5-2b-q4", t1, 16, 1200.0),
                report("qwen3.5-4b-q4", t1, 17, 2600.0),
            ],
        );
        assert_eq!(c[0].model, "qwen3.5-2b-q4");
    }

    #[test]
    fn only_measured_tiers_and_known_models_are_chosen() {
        let m = manifest();
        let mut old = report("qwen3.5-2b-q4", HardwareTier::T2, 20, 100.0);
        old.suite = "tasks-0".into();
        let c = pick(
            &m,
            &[
                old,
                report("not-in-manifest", HardwareTier::T1, 20, 100.0),
                report("qwen3.5-2b-q4", HardwareTier::T3, 0, 100.0),
            ],
        );
        assert!(c.is_empty(), "{c:?}");
    }

    #[test]
    fn applying_replaces_the_tier_default_and_stays_valid() {
        let mut m = manifest();
        let choose = |model: &str| Choice {
            tier: HardwareTier::T1,
            model: model.into(),
            success_rate: 1.0,
            first_action_p50: 1.0,
        };
        apply(&mut m, &[choose("qwen3.5-4b-q4")]);
        apply(&mut m, &[choose("qwen3.5-2b-q4")]);
        m.validate().unwrap();
        assert_eq!(
            m.default_for(ModelRole::Planner, HardwareTier::T1)
                .unwrap()
                .id,
            "qwen3.5-2b-q4"
        );
    }

    #[test]
    fn timing_summary_compares_with_targets() {
        let t = ActionTiming {
            kind: "click".into(),
            line_ms: 2000.0,
            ..Default::default()
        };
        let text = render_timings(&[t]);
        assert!(text.contains("misses the 1500 ms target"), "{text}");
        assert!(text.contains("no data"), "{text}");
    }
}
