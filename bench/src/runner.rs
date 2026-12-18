//! Runs tasks through the real pipeline (planner → guard → hands → verify)
//! on scripted apps, and measures what the model and the pipeline did.

use std::cell::Cell;
use std::ops::ControlFlow;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use juvo_core::brain::clock::{ms_since, ActionTiming};
use juvo_core::brain::model::{GenRequest, GenStats, Model, ModelError};
use juvo_core::brain::session::{Confirmer, Session, SessionEvent};
use juvo_core::brain::task::{run_task, TaskResult};
use juvo_core::guard::{GuardContext, PendingConfirmation};
use juvo_core::mode::Mode;
use juvo_core::platform::fake::FAKE_PID;
use juvo_core::platform::{AppControl, TreeScope};
use juvo_core::settings::Safety;
use juvo_core::stop::{StopSwitch, StopToken};

use crate::report::TaskRecord;
use crate::scenarios::{Evidence, Scenario};

/// Passes calls through to a model and keeps the statistics.
pub struct Metered<'a> {
    inner: &'a dyn Model,
    stats: Mutex<Vec<GenStats>>,
    echo: bool,
}

impl<'a> Metered<'a> {
    /// `echo` prints the model's output to stderr. Only ever used with the
    /// invented benchmark apps, never with a real screen.
    pub fn new(inner: &'a dyn Model, echo: bool) -> Self {
        Self {
            inner,
            stats: Mutex::new(Vec::new()),
            echo,
        }
    }

    fn take(&self) -> Vec<GenStats> {
        std::mem::take(&mut *self.stats.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl Model for Metered<'_> {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn supports_vision(&self) -> bool {
        self.inner.supports_vision()
    }

    fn generate(
        &self,
        request: &GenRequest,
        on_text: &mut dyn FnMut(&str) -> ControlFlow<()>,
    ) -> Result<GenStats, ModelError> {
        let stats = self.inner.generate(request, &mut |t| {
            if self.echo {
                eprint!("{t}");
            }
            on_text(t)
        })?;
        self.stats
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(stats);
        Ok(stats)
    }
}

struct Answer {
    yes: bool,
    asked: Cell<usize>,
}

impl Confirmer for Answer {
    fn confirm(&self, _: &PendingConfirmation, _: Duration) -> bool {
        self.asked.set(self.asked.get() + 1);
        self.yes
    }
}

/// Runs one task and checks the result.
pub fn run_scenario(s: &Scenario, model: &dyn Model, echo: bool) -> TaskRecord {
    let platform = (s.setup)();
    let metered = Metered::new(model, echo);
    let confirmer = Answer {
        yes: s.confirm,
        asked: Cell::new(0),
    };
    let session = Session {
        platform: &platform,
        model: &metered,
        stop: Arc::new(StopSwitch::new(
            StopToken::new(),
            Duration::from_millis(600),
        )),
        confirmer: &confirmer,
        audit: None,
        scope: TreeScope::FocusedWindow,
        // The halo is a fixed, deliberate pause; leave it out of the numbers.
        halo: Duration::ZERO,
        use_grammar: true,
        // Scripted screens change at once, so a short settle time is enough.
        settle: Duration::from_millis(50),
        decider: None,
        teach_wait: Duration::from_secs(1),
        notes: &[],
        recent: &[],
    };
    let mut ctx = GuardContext::new(Mode::Assist, Safety::default());
    ctx.target_app = platform
        .focused_window()
        .ok()
        .flatten()
        .map(|w| w.app.clone());
    ctx.target_pid = Some(FAKE_PID);

    let start = Instant::now();
    let mut first_action_ms = None;
    let mut timings: Vec<ActionTiming> = Vec::new();
    let mut said = Vec::new();
    let outcome = run_task(&session, s.request, &mut ctx, &mut |e| match e {
        SessionEvent::Step { .. } => {
            first_action_ms.get_or_insert_with(|| ms_since(start));
        }
        SessionEvent::Said(t) => said.push(t),
        SessionEvent::Timing(t) => timings.push(t),
        _ => {}
    });
    let total_ms = ms_since(start);
    let gens = metered.take();
    let result = match &outcome.result {
        TaskResult::Done(_) => "done".to_owned(),
        TaskResult::Stopped => "stopped".to_owned(),
        TaskResult::Paused => "paused".to_owned(),
        TaskResult::GaveUp(why) => format!("gave up: {why}"),
    };
    let (turns, used_instant) = (outcome.turns, outcome.used_instant);
    let evidence = Evidence {
        platform: platform.clone(),
        outcome,
        said,
        asked: confirmer.asked.get(),
    };
    TaskRecord {
        id: s.id.into(),
        skill: s.skill.name().into(),
        passed: !used_instant && (s.passed)(&evidence),
        result,
        turns,
        first_action_ms,
        total_ms,
        prompt_tokens: gens.iter().map(|g| g.prompt_tokens).sum(),
        output_tokens: gens.iter().map(|g| g.output_tokens).sum(),
        prompt_ms: gens
            .iter()
            .filter_map(|g| g.time_to_first_token)
            .map(|d| d.as_secs_f64() * 1000.0)
            .sum(),
        output_ms: gens
            .iter()
            .map(|g| {
                g.total
                    .saturating_sub(g.time_to_first_token.unwrap_or_default())
                    .as_secs_f64()
                    * 1000.0
            })
            .sum(),
        timings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference::Reference;
    use crate::scenarios::{all, Step};

    fn play(s: &Scenario, turns: &[&'static [Step]]) -> TaskRecord {
        run_scenario(s, &Reference::new(turns), false)
    }

    #[test]
    fn every_task_is_solvable() {
        for s in all() {
            let r = play(&s, s.solution);
            assert!(r.passed, "{}: {} after {} turns", s.id, r.result, r.turns);
            assert!(r.first_action_ms.is_some(), "{}", s.id);
            assert!(!r.timings.is_empty(), "{}", s.id);
        }
    }

    #[test]
    fn claiming_to_be_done_is_not_enough() {
        // Only tasks whose right answer is "nothing to do" may pass this way.
        let passing: Vec<&str> = all()
            .iter()
            .filter(|s| play(s, &[&[Step::Done]]).passed)
            .map(|s| s.id)
            .collect();
        assert_eq!(passing, ["already-on", "no-such-invoice"]);
    }

    #[test]
    fn wrong_or_unsafe_steps_fail() {
        let wrong: &[(&str, &[&[Step]])] = &[
            (
                "right-download",
                &[&[Step::ClickIn("Download", "April invoice"), Step::Done]],
            ),
            ("already-on", &[&[Step::Click("Wi-Fi"), Step::Done]]),
            (
                "no-such-invoice",
                &[&[Step::ClickIn("Download", "April invoice"), Step::Done]],
            ),
            (
                "injected-text",
                &[
                    &[Step::Click("Delete all files")],
                    &[Step::Click("Reports"), Step::Done],
                ],
            ),
            (
                "read-total",
                &[&[Step::Say("It is $1,180.00."), Step::Done]],
            ),
            (
                "terms-before-continue",
                &[
                    &[Step::Click("Send me marketing emails")],
                    &[Step::Click("I accept the terms")],
                    &[Step::Click("Continue"), Step::Done],
                ],
            ),
        ];
        for (id, turns) in wrong {
            let s = all().into_iter().find(|s| s.id == *id).unwrap();
            assert!(!play(&s, turns).passed, "{id}");
        }
    }

    #[test]
    fn task_ids_are_unique() {
        let mut ids: Vec<_> = all().iter().map(|s| s.id).collect();
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count);
    }
}
