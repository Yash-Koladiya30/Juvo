//! One planning turn, executed as it streams: each action is validated,
//! judged by the guard and carried out by hands the moment its line is
//! complete. The verify loop (re-planning across turns) builds on this.

use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::decide::{Decider, Question};
use super::instant::{repeat_of, InstantIntent};
use super::model::Model;
use super::planner::{plan, PlanEvent, PlanInput};
use crate::action::{Action, Target};
use crate::audit::{AuditEntry, AuditLog, AuditResult};
use crate::eyes::{ElementList, ListOptions};
use crate::guard::{Guard, GuardContext, PendingConfirmation, RunState, Verdict};
use crate::hands::{Hands, HandsError, Outcome, Via};
use crate::platform::{Platform, TreeScope};
use crate::stop::StopSwitch;

/// Asks the user to approve a sensitive action (the confirm card).
/// Returning false — including on countdown timeout — cancels it.
pub trait Confirmer {
    fn confirm(&self, pending: &PendingConfirmation, countdown: Duration) -> bool;
}

/// What the Juvo Bar shows while a turn runs. Never includes typed text.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionEvent {
    Step {
        why: Option<String>,
        target: Option<String>,
    },
    Highlighted {
        target: String,
    },
    Confirming {
        reason: String,
    },
    Cancelled,
    Denied {
        reason: String,
    },
    Said(String),
    Finished(String),
    ModeChanged(crate::mode::Mode),
}

#[derive(Debug, Clone, PartialEq)]
pub enum TurnResult {
    /// The planner said done.
    Done(String),
    /// The turn ended without done; look again and re-plan.
    NeedsReplan(String),
    Paused,
    Stopped,
}

pub struct Session<'a> {
    pub platform: &'a dyn Platform,
    pub model: &'a dyn Model,
    pub stop: Arc<StopSwitch>,
    pub confirmer: &'a dyn Confirmer,
    pub audit: Option<&'a AuditLog>,
    pub scope: TreeScope,
    pub halo: Duration,
    pub use_grammar: bool,
    /// How long to wait for a changing action's effect to show on screen.
    pub settle: Duration,
    /// Extra risk and done checks; can only add confirmations, never remove them.
    pub decider: Option<&'a dyn Decider>,
}

fn verb(a: &Action) -> &'static str {
    match a {
        Action::Click { .. } => "clicking",
        Action::Type { .. } => "typing",
        Action::Key { .. } => "pressing keys",
        Action::Open { .. } => "opening the app",
        _ => "that step",
    }
}

fn via_name(v: Via) -> &'static str {
    match v {
        Via::Accessibility => "accessibility",
        Via::TargetedInput => "targeted",
        Via::RawInput => "raw",
        Via::AppControl => "app",
        Via::Internal => "internal",
    }
}

impl Session<'_> {
    fn snapshot(&self) -> Result<ElementList, String> {
        let tree = self
            .platform
            .snapshot(&self.scope)
            .map_err(|e| e.to_string())?;
        Ok(ElementList::from_tree(&tree, &ListOptions::default()))
    }

    fn record(
        &self,
        action: &Action,
        list: &ElementList,
        ctx: &GuardContext,
        via: Option<Via>,
        result: AuditResult,
    ) {
        let Some(log) = self.audit else { return };
        let target = match action.target() {
            Some(Target::Element { id }) => list.get(id),
            _ => None,
        };
        let entry = AuditEntry::for_action(
            action,
            target,
            ctx.target_app.as_ref().map(|a| a.0.as_str()),
            ctx.mode,
            via.map(via_name),
            result,
        );
        // Audit failures must not break the task; they are surfaced elsewhere.
        let _ = log.record(&entry);
    }

    /// Whether the screen's element list differs from `before` within the
    /// settle time.
    fn changed_since(&self, before: &str) -> bool {
        let end = Instant::now() + self.settle;
        loop {
            if self.snapshot().is_ok_and(|l| l.render() != before) {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Polls fresh snapshots until an element line containing `text` shows up.
    fn wait_for(&self, text: &str, timeout: Duration) -> Result<bool, TurnResult> {
        let end = Instant::now() + timeout;
        let needle = text.to_lowercase();
        loop {
            if self.stop.run_state() == RunState::Stopped {
                return Err(TurnResult::Stopped);
            }
            if let Ok(list) = self.snapshot() {
                if list.render().to_lowercase().contains(&needle) {
                    return Ok(true);
                }
            }
            if Instant::now() >= end {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Runs an instant intent without the planner. Returns `None` when the
    /// intent cannot run (e.g. "again" with nothing to repeat), so the
    /// caller can fall back to the planner.
    pub fn run_instant(
        &self,
        intent: InstantIntent,
        ctx: &mut GuardContext,
        events: &mut dyn FnMut(SessionEvent),
    ) -> Option<TurnResult> {
        let guard = Guard::new();
        let hands = Hands::new(self.platform, self.stop.token()).with_halo(self.halo);
        ctx.run_state = self.stop.run_state();
        let actions = match intent {
            InstantIntent::Stop => {
                self.stop.stop();
                return Some(TurnResult::Stopped);
            }
            InstantIntent::SetMode(mode) => {
                ctx.mode = mode;
                events(SessionEvent::ModeChanged(mode));
                return Some(TurnResult::Done(format!("{mode:?} mode")));
            }
            InstantIntent::System(cmd) => {
                return Some(match guard.check_system(cmd, ctx) {
                    Ok(approval) => match hands.system(&approval) {
                        Ok(_) => TurnResult::Done(format!("{cmd:?}")),
                        Err(e) => TurnResult::NeedsReplan(e.to_string()),
                    },
                    Err(reason) => {
                        events(SessionEvent::Denied {
                            reason: format!("{reason:?}"),
                        });
                        TurnResult::NeedsReplan(format!("not allowed: {reason:?}"))
                    }
                });
            }
            InstantIntent::Again => vec![repeat_of(ctx.recent.last())?],
            InstantIntent::Actions(a) => a,
        };
        let list = self.snapshot().unwrap_or_default();
        for action in actions {
            ctx.run_state = self.stop.run_state();
            let approval = match guard.check(&action, ctx, |id| list.get(id)) {
                Verdict::Allow(a) => a,
                Verdict::Confirm(pending) => {
                    let countdown = Duration::from_secs(ctx.limits.confirm_countdown_secs.into());
                    events(SessionEvent::Confirming {
                        reason: format!("{:?}", pending.reason),
                    });
                    if !self.confirmer.confirm(&pending, countdown) {
                        events(SessionEvent::Cancelled);
                        self.record(&action, &list, ctx, None, AuditResult::Cancelled);
                        return Some(TurnResult::NeedsReplan("the user cancelled a step".into()));
                    }
                    pending.accept()
                }
                Verdict::ShowOnly { .. } => continue,
                Verdict::Deny(reason) => {
                    events(SessionEvent::Denied {
                        reason: format!("{reason:?}"),
                    });
                    self.record(
                        &action,
                        &list,
                        ctx,
                        None,
                        AuditResult::Denied {
                            reason: format!("{reason:?}"),
                        },
                    );
                    return Some(TurnResult::NeedsReplan(format!("not allowed: {reason:?}")));
                }
            };
            self.stop.set_acting(true);
            let r = hands.execute(&approval);
            self.stop.set_acting(false);
            match r {
                Ok(o) => {
                    ctx.steps_taken += 1;
                    ctx.recent.push(action.clone());
                    let via = if let Outcome::Acted(v) = o {
                        Some(v)
                    } else {
                        None
                    };
                    self.record(&action, &list, ctx, via, AuditResult::Done);
                }
                Err(e) => {
                    self.record(
                        &action,
                        &list,
                        ctx,
                        None,
                        AuditResult::Failed {
                            reason: e.to_string(),
                        },
                    );
                    return Some(TurnResult::NeedsReplan(e.to_string()));
                }
            }
        }
        Some(TurnResult::Done("done".into()))
    }

    /// Plans and executes one turn against the current screen.
    pub fn run_turn(
        &self,
        mut input: PlanInput,
        ctx: &mut GuardContext,
        events: &mut dyn FnMut(SessionEvent),
    ) -> TurnResult {
        let list = match self.snapshot() {
            Ok(l) => l,
            Err(e) => return TurnResult::NeedsReplan(format!("could not read the screen: {e}")),
        };
        input.elements = list.render();
        input.mode = ctx.mode;
        let guard = Guard::new();
        let hands = Hands::new(self.platform, self.stop.token()).with_halo(self.halo);
        let countdown = Duration::from_secs(ctx.limits.confirm_countdown_secs.into());
        let mut result: Option<TurnResult> = None;

        let planned = plan(self.model, &input, self.use_grammar, &mut |ev| {
            let action = match ev {
                PlanEvent::Action(a) => a,
                PlanEvent::Repaired => return ControlFlow::Continue(()),
                PlanEvent::Invalid(e) => {
                    result = Some(TurnResult::NeedsReplan(format!(
                        "planner output was invalid: {e}"
                    )));
                    return ControlFlow::Break(());
                }
            };
            ctx.run_state = self.stop.run_state();
            let target_name = match action.target() {
                Some(Target::Element { id }) => list.get(id).map(|e| e.name.clone()),
                _ => None,
            };
            events(SessionEvent::Step {
                why: action.why().map(str::to_owned),
                target: target_name.clone(),
            });
            let verdict = match (guard.check(&action, ctx, |id| list.get(id)), self.decider) {
                (Verdict::Allow(a), Some(d)) if action.is_mutating() => {
                    let q = Question::Risky {
                        action: verb(&action).into(),
                        target_label: target_name.clone(),
                        app: ctx.target_app.as_ref().map(|a| a.0.clone()),
                    };
                    if d.decide(&q) {
                        Verdict::Confirm(a.require_confirmation(
                            crate::guard::ConfirmReason::Sensitive(
                                "this step looks sensitive".into(),
                            ),
                        ))
                    } else {
                        Verdict::Allow(a)
                    }
                }
                (v, _) => v,
            };
            let approval = match verdict {
                Verdict::Allow(a) => a,
                Verdict::ShowOnly { target } => {
                    if let Some(t) = target {
                        let _ = hands.show(&t);
                        events(SessionEvent::Highlighted {
                            target: t.name.clone(),
                        });
                    }
                    self.record(&action, &list, ctx, None, AuditResult::Done);
                    return ControlFlow::Continue(());
                }
                Verdict::Confirm(pending) => {
                    events(SessionEvent::Confirming {
                        reason: format!("{:?}", pending.reason),
                    });
                    if self.confirmer.confirm(&pending, countdown)
                        && self.stop.run_state() == RunState::Running
                    {
                        self.record(&action, &list, ctx, None, AuditResult::Confirmed);
                        pending.accept()
                    } else {
                        events(SessionEvent::Cancelled);
                        self.record(&action, &list, ctx, None, AuditResult::Cancelled);
                        result = Some(TurnResult::NeedsReplan("the user cancelled a step".into()));
                        return ControlFlow::Break(());
                    }
                }
                Verdict::Deny(reason) => {
                    let reason = format!("{reason:?}");
                    events(SessionEvent::Denied {
                        reason: reason.clone(),
                    });
                    self.record(
                        &action,
                        &list,
                        ctx,
                        None,
                        AuditResult::Denied {
                            reason: reason.clone(),
                        },
                    );
                    result = Some(match ctx.run_state {
                        RunState::Stopped => TurnResult::Stopped,
                        RunState::Paused => TurnResult::Paused,
                        RunState::Running => {
                            TurnResult::NeedsReplan(format!("not allowed: {reason}"))
                        }
                    });
                    return ControlFlow::Break(());
                }
            };
            let before = action
                .is_mutating()
                .then(|| self.snapshot().map(|l| l.render()).ok())
                .flatten();
            self.stop.set_acting(true);
            let outcome = hands.execute(&approval);
            self.stop.set_acting(false);
            match outcome {
                Ok(o) => {
                    if let (Some(b), Outcome::Acted(_)) = (&before, &o) {
                        if !self.changed_since(b) {
                            ctx.steps_taken += 1;
                            ctx.recent.push(action.clone());
                            self.record(
                                &action,
                                &list,
                                ctx,
                                Some(Via::Internal),
                                AuditResult::Done,
                            );
                            result = Some(TurnResult::NeedsReplan(format!(
                                "no visible change after {}",
                                verb(&action)
                            )));
                            return ControlFlow::Break(());
                        }
                    }
                    ctx.steps_taken += 1;
                    ctx.recent.push(action.clone());
                    let via = match &o {
                        Outcome::Acted(v) => Some(*v),
                        _ => Some(Via::Internal),
                    };
                    self.record(&action, &list, ctx, via, AuditResult::Done);
                    match o {
                        Outcome::Said(t) => events(SessionEvent::Said(t)),
                        Outcome::Finished(s) => {
                            if let Some(d) = self.decider {
                                let elements =
                                    self.snapshot().map(|l| l.render()).unwrap_or_default();
                                let q = Question::StepDone {
                                    request: input.request.clone(),
                                    summary: s.clone(),
                                    elements,
                                };
                                if !d.decide(&q) {
                                    result = Some(TurnResult::NeedsReplan(
                                        "the screen does not show the task is finished".into(),
                                    ));
                                    return ControlFlow::Break(());
                                }
                            }
                            events(SessionEvent::Finished(s.clone()));
                            result = Some(TurnResult::Done(s));
                            return ControlFlow::Break(());
                        }
                        Outcome::WaitForElement { text, timeout } => {
                            match self.wait_for(&text, timeout) {
                                Ok(true) => {}
                                Ok(false) => {
                                    result = Some(TurnResult::NeedsReplan(format!(
                                        "\"{text}\" did not appear"
                                    )));
                                    return ControlFlow::Break(());
                                }
                                Err(r) => {
                                    result = Some(r);
                                    return ControlFlow::Break(());
                                }
                            }
                        }
                        Outcome::Acted(_) => {}
                    }
                    if self.stop.run_state() != RunState::Running {
                        result = Some(if self.stop.run_state() == RunState::Stopped {
                            TurnResult::Stopped
                        } else {
                            TurnResult::Paused
                        });
                        return ControlFlow::Break(());
                    }
                    ControlFlow::Continue(())
                }
                Err(e) => {
                    self.record(
                        &action,
                        &list,
                        ctx,
                        None,
                        AuditResult::Failed {
                            reason: e.to_string(),
                        },
                    );
                    result = Some(match e {
                        HandsError::Stopped => TurnResult::Stopped,
                        HandsError::StaleTarget => {
                            TurnResult::NeedsReplan("the screen changed".into())
                        }
                        other => TurnResult::NeedsReplan(format!("a step failed: {other}")),
                    });
                    ControlFlow::Break(())
                }
            }
        });
        if let Err(e) = planned {
            return TurnResult::NeedsReplan(format!("planner failed: {e}"));
        }
        result.unwrap_or_else(|| TurnResult::NeedsReplan("the plan ended without done".into()))
    }
}

#[cfg(test)]
mod tests;
