//! One planning turn, executed as it streams: each action is validated,
//! judged by the guard and carried out by hands the moment its line is
//! complete. The verify loop (re-planning across turns) builds on this.

use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::clock::{ms_since, ActionTiming};
use super::decide::{Decider, Question};
use super::instant::{is_untargeted, repeat_of, InstantIntent};
use super::model::Model;
use super::planner::{plan, PlanEvent, PlanInput};
use crate::action::{Action, Target};
use crate::audit::{AuditEntry, AuditLog, AuditResult};
use crate::eyes::{ElementList, ListOptions};
use crate::guard::{Guard, GuardContext, PendingConfirmation, RunState, Verdict};
use crate::hands::{Hands, HandsError, Outcome, Via};
use crate::platform::{Platform, PlatformError, TreeScope};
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
    /// How long the action just carried out took (timings only).
    Timing(ActionTiming),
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
    /// intent cannot run ("again" with nothing to repeat, or opening an app
    /// that does not exist), so the caller can fall back to the planner.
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
                let guard_start = Instant::now();
                let verdict = guard.check_system(cmd, ctx);
                let guard_ms = ms_since(guard_start);
                return Some(match verdict {
                    Ok(approval) => {
                        let execute_start = Instant::now();
                        let r = hands.system(&approval);
                        let execute_ms = ms_since(execute_start);
                        match r {
                            Ok(_) => {
                                events(SessionEvent::Timing(ActionTiming {
                                    kind: "instant".into(),
                                    guard_ms,
                                    execute_ms,
                                    ..Default::default()
                                }));
                                TurnResult::Done(format!("{cmd:?}"))
                            }
                            Err(e) => TurnResult::NeedsReplan(e.to_string()),
                        }
                    }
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
        // Reading the screen is slow; instant actions only need it when a
        // repeated action names an element.
        let observe_start = Instant::now();
        let list = if actions.iter().all(is_untargeted) {
            ElementList::default()
        } else {
            self.snapshot().unwrap_or_default()
        };
        let observe_ms = ms_since(observe_start);
        for (step, action) in (0..).zip(actions) {
            ctx.run_state = self.stop.run_state();
            let guard_start = Instant::now();
            let verdict = guard.check(&action, ctx, |id| list.get(id));
            let guard_ms = ms_since(guard_start);
            let approval = match verdict {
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
            let execute_start = Instant::now();
            self.stop.set_acting(true);
            let r = hands.execute(&approval);
            self.stop.set_acting(false);
            match r {
                Ok(o) => {
                    events(SessionEvent::Timing(ActionTiming {
                        kind: "instant".into(),
                        step,
                        observe_ms,
                        guard_ms,
                        execute_ms: ms_since(execute_start),
                        ..Default::default()
                    }));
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
                    // No such app: "go to the Reports tab" was about
                    // something on screen, so let the planner look.
                    let not_an_app = matches!(action, Action::Open { .. })
                        && matches!(e, HandsError::Platform(PlatformError::NotFound(_)));
                    if not_an_app && step == 0 {
                        return None;
                    }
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
        let observe_start = Instant::now();
        let list = match self.snapshot() {
            Ok(l) => l,
            Err(e) => return TurnResult::NeedsReplan(format!("could not read the screen: {e}")),
        };
        input.elements = list.render();
        let observe_ms = ms_since(observe_start);
        input.mode = ctx.mode;
        let guard = Guard::new();
        let hands = Hands::new(self.platform, self.stop.token()).with_halo(self.halo);
        let countdown = Duration::from_secs(ctx.limits.confirm_countdown_secs.into());
        let mut step = 0;

        // Judges and carries out one action; `Break` ends the turn.
        let mut act = |action: Action, line_ms: f64| -> ControlFlow<TurnResult> {
            ctx.run_state = self.stop.run_state();
            let target_name = match action.target() {
                Some(Target::Element { id }) => list.get(id).map(|e| e.name.clone()),
                _ => None,
            };
            events(SessionEvent::Step {
                why: action.why().map(str::to_owned),
                target: target_name.clone(),
            });
            let guard_start = Instant::now();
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
            let guard_ms = ms_since(guard_start);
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
                        return ControlFlow::Break(TurnResult::NeedsReplan(
                            "the user cancelled a step".into(),
                        ));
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
                    return ControlFlow::Break(match ctx.run_state {
                        RunState::Stopped => TurnResult::Stopped,
                        RunState::Paused => TurnResult::Paused,
                        RunState::Running => {
                            TurnResult::NeedsReplan(format!("not allowed: {reason}"))
                        }
                    });
                }
            };
            let execute_start = Instant::now();
            let before = action
                .is_mutating()
                .then(|| self.snapshot().map(|l| l.render()).ok())
                .flatten();
            self.stop.set_acting(true);
            let outcome = hands.execute(&approval);
            self.stop.set_acting(false);
            let mut timing = ActionTiming {
                kind: action.kind().into(),
                step,
                observe_ms,
                line_ms,
                guard_ms,
                execute_ms: ms_since(execute_start),
                effect_ms: 0.0,
            };
            match outcome {
                Ok(o) => {
                    step += 1;
                    if let (Some(b), Outcome::Acted(_)) = (&before, &o) {
                        let effect_start = Instant::now();
                        let changed = self.changed_since(b);
                        timing.effect_ms = ms_since(effect_start);
                        if !changed {
                            events(SessionEvent::Timing(timing));
                            ctx.steps_taken += 1;
                            ctx.recent.push(action.clone());
                            self.record(
                                &action,
                                &list,
                                ctx,
                                Some(Via::Internal),
                                AuditResult::Done,
                            );
                            return ControlFlow::Break(TurnResult::NeedsReplan(format!(
                                "no visible change after {}",
                                verb(&action)
                            )));
                        }
                    }
                    ctx.steps_taken += 1;
                    ctx.recent.push(action.clone());
                    let via = match &o {
                        Outcome::Acted(v) => Some(*v),
                        _ => Some(Via::Internal),
                    };
                    self.record(&action, &list, ctx, via, AuditResult::Done);
                    let waited = match &o {
                        Outcome::WaitForElement { text, timeout } => {
                            let effect_start = Instant::now();
                            let r = self.wait_for(text, *timeout);
                            timing.effect_ms = ms_since(effect_start);
                            Some(r)
                        }
                        _ => None,
                    };
                    events(SessionEvent::Timing(timing));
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
                                    return ControlFlow::Break(TurnResult::NeedsReplan(
                                        "the screen does not show the task is finished".into(),
                                    ));
                                }
                            }
                            events(SessionEvent::Finished(s.clone()));
                            return ControlFlow::Break(TurnResult::Done(s));
                        }
                        Outcome::WaitForElement { text, .. } => match waited {
                            Some(Ok(false)) => {
                                return ControlFlow::Break(TurnResult::NeedsReplan(format!(
                                    "\"{text}\" did not appear"
                                )));
                            }
                            Some(Err(r)) => return ControlFlow::Break(r),
                            Some(Ok(true)) | None => {}
                        },
                        Outcome::Acted(_) => {}
                    }
                    if self.stop.run_state() != RunState::Running {
                        return ControlFlow::Break(if self.stop.run_state() == RunState::Stopped {
                            TurnResult::Stopped
                        } else {
                            TurnResult::Paused
                        });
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
                    ControlFlow::Break(match e {
                        HandsError::Stopped => TurnResult::Stopped,
                        HandsError::StaleTarget => {
                            TurnResult::NeedsReplan("the screen changed".into())
                        }
                        other => TurnResult::NeedsReplan(format!("a step failed: {other}")),
                    })
                }
            }
        };

        let mut result: Option<TurnResult> = None;
        let plan_start = Instant::now();
        // Time spent in `act`, which runs while the model is mid-stream.
        let mut acting = Duration::ZERO;
        let planned = plan(self.model, &input, self.use_grammar, &mut |ev| {
            let flow = match ev {
                PlanEvent::Action(a) => {
                    let line = plan_start.elapsed().saturating_sub(acting);
                    let act_start = Instant::now();
                    let flow = act(a, line.as_secs_f64() * 1000.0);
                    acting += act_start.elapsed();
                    flow
                }
                PlanEvent::Repaired => ControlFlow::Continue(()),
                PlanEvent::Invalid(e) => ControlFlow::Break(TurnResult::NeedsReplan(format!(
                    "planner output was invalid: {e}"
                ))),
            };
            match flow {
                ControlFlow::Continue(()) => ControlFlow::Continue(()),
                ControlFlow::Break(r) => {
                    result = Some(r);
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
