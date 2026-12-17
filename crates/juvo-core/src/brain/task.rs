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

/// Describes past actions for the planner's "done so far" list.
fn history_line(a: &crate::action::Action) -> String {
    serde_json::to_string(a).unwrap_or_default()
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
                TurnResult::NeedsReplan(why) => TaskResult::GaveUp(why),
            };
            return TaskOutcome {
                result,
                turns: 0,
                replans: 0,
                used_instant: true,
            };
        }
    }
    let mut problems: Vec<String> = Vec::new();
    let mut turns = 0;
    let mut replans = 0;
    let timeout = Duration::from_secs(ctx.limits.task_timeout_secs.into());
    loop {
        if ctx.task_started.elapsed() > timeout {
            return TaskOutcome {
                result: TaskResult::GaveUp("ran out of time".into()),
                turns,
                replans,
                used_instant: false,
            };
        }
        let mut input = PlanInput::new(request, "");
        input.history = ctx.recent.iter().map(history_line).collect();
        input
            .history
            .extend(problems.iter().map(|p| format!("Problem: {p}")));
        turns += 1;
        match session.run_turn(input, ctx, events) {
            TurnResult::Done(s) => {
                return TaskOutcome {
                    result: TaskResult::Done(s),
                    turns,
                    replans,
                    used_instant: false,
                }
            }
            TurnResult::Stopped => {
                return TaskOutcome {
                    result: TaskResult::Stopped,
                    turns,
                    replans,
                    used_instant: false,
                }
            }
            TurnResult::Paused => {
                return TaskOutcome {
                    result: TaskResult::Paused,
                    turns,
                    replans,
                    used_instant: false,
                }
            }
            TurnResult::NeedsReplan(why) => {
                let hard_limit = why.contains("StepLimit")
                    || why.contains("TimeLimit")
                    || why.contains("Repeated");
                if hard_limit || replans >= ctx.limits.max_replans {
                    return TaskOutcome {
                        result: TaskResult::GaveUp(why),
                        turns,
                        replans,
                        used_instant: false,
                    };
                }
                replans += 1;
                problems.push(why);
                problems.truncate(6);
            }
        }
    }
}

#[cfg(test)]
mod tests;
