//! The task loop: plan, act, look again, re-plan — until done, stopped, or
//! a limit is reached (SPEC §5.5.3).

use std::time::Duration;

use super::instant::recognize;
use super::planner::PlanInput;
use super::session::{Session, SessionEvent, TurnResult};
use crate::guard::GuardContext;

#[derive(Debug, Clone, PartialEq)]
pub enum TaskResult {
    Done(String),
    Stopped,
    Paused,
    /// Juvo could not finish; the reason is shown to the user.
    GaveUp(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct TaskOutcome {
    pub result: TaskResult,
    pub turns: u32,
    pub replans: u32,
    pub used_instant: bool,
}

pub fn run_task(
    session: &Session<'_>,
    request: &str,
    ctx: &mut GuardContext,
    events: &mut dyn FnMut(SessionEvent),
) -> TaskOutcome {
    session.stop.start_task();
    if let Some(intent) = recognize(request) {
        if let Some(r) = session.run_instant(intent, ctx, events) {
            let result = match r {
                TurnResult::Done(s) => TaskResult::Done(s),
                TurnResult::Stopped => TaskResult::Stopped,
                TurnResult::Paused => TaskResult::Paused,
                TurnResult::NeedsReplan(why)
                | TurnResult::LimitReached(why)
                | TurnResult::ModelFailed(why) => TaskResult::GaveUp(why),
                // Instant intents finish in one go.
                TurnResult::LookAgain | TurnResult::Unconfirmed(_) => {
                    TaskResult::Done("done".into())
                }
            };
            return TaskOutcome {
                result,
                turns: 0,
                replans: 0,
                used_instant: true,
            };
        }
    }
    let mut history: Vec<String> = Vec::new();
    let mut turns = 0;
    let mut replans = 0;
    let timeout = Duration::from_secs(ctx.limits.task_timeout_secs.into());
    let result = loop {
        if ctx.task_started.elapsed() > timeout {
            break TaskResult::GaveUp("ran out of time".into());
        }
        let mut input = PlanInput::new(request, "");
        input.notes = session.notes.to_vec();
        input.recent = session.recent.to_vec();
        input.history.clone_from(&history);
        turns += 1;
        let turn = session.run_turn(input, ctx, &mut |e| {
            if let SessionEvent::Completed(step) = &e {
                history.push(step.clone());
            }
            events(e);
        });
        match turn {
            TurnResult::Done(s) => break TaskResult::Done(s),
            TurnResult::Stopped => break TaskResult::Stopped,
            TurnResult::Paused => break TaskResult::Paused,
            TurnResult::LimitReached(why) | TurnResult::ModelFailed(why) => {
                break TaskResult::GaveUp(why)
            }
            // Every such turn carried out a step, so the step limit ends it.
            TurnResult::LookAgain => {}
            TurnResult::Unconfirmed(summary) => history.push(format!(
                "Expected result: {summary} If the screen shows that, use done."
            )),
            TurnResult::NeedsReplan(why) => {
                if replans >= ctx.limits.max_replans {
                    break TaskResult::GaveUp(why);
                }
                replans += 1;
                history.push(format!("Problem: {why}"));
            }
        }
    };
    TaskOutcome {
        result,
        turns,
        replans,
        used_instant: false,
    }
}

#[cfg(test)]
mod tests;
