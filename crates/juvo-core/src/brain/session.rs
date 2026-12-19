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
use crate::eyes::{ElementList, ListOptions, NumberedElement};
use crate::guard::{
    ConfirmReason, DenyReason, Guard, GuardContext, PendingConfirmation, RunState, Verdict,
};
use crate::hands::{Hands, HandsError, Outcome, Via};
use crate::mode::Mode;
use crate::platform::{OverlayItem, OverlayScene, Platform, PlatformError, Point, Role, TreeScope};
use crate::skills::SkillStep;
use crate::stop::StopSwitch;

/// Asks the user to approve a sensitive action (the confirm card). It waits
/// for an answer, with no countdown; returning false (Cancel, Esc, a stop)
/// cancels the action.
pub trait Confirmer {
    fn confirm(&self, pending: &PendingConfirmation) -> bool;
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
    /// A step was carried out, in words: `Clicked button "Save"`.
    Completed(String),
    /// The same step as a recipe step, or `None` when it cannot be repeated
    /// from a recipe (see `SkillStep::record`).
    Recorded(Option<SkillStep>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum TurnResult {
    /// The planner said done.
    Done(String),
    /// The planned steps were carried out; read the new screen and go on.
    LookAgain,
    /// The planner said done before seeing the screen its steps led to. Read
    /// it and let the planner confirm. Holds the summary it gave.
    Unconfirmed(String),
    /// Something did not work; look again and plan differently.
    NeedsReplan(String),
    /// The step or time limit was reached; the task cannot go on.
    LimitReached(String),
    /// The model cannot be used at all (no connection, wrong key, refused).
    ModelFailed(String),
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
    /// Teach mode: how long to wait for the user to do the step shown.
    pub teach_wait: Duration,
    /// What the user asked Juvo to remember; given to the planner.
    pub notes: &'a [String],
    /// The user's recent requests, oldest first; given to the planner.
    pub recent: &'a [String],
}

/// What Teach mode tells the user to do for one step.
pub fn teach_caption(action: &Action, target: Option<&NumberedElement>) -> String {
    let named = target.map(|t| t.name.trim()).filter(|n| !n.is_empty());
    let on = |verb: &str| match named {
        Some(n) => format!("{verb} “{n}”"),
        None => format!("{verb} here"),
    };
    match action {
        Action::Click { .. } => on("Click"),
        // What goes into a password field is the user's own business.
        Action::Type { .. } if target.is_some_and(|t| t.states.secure) => {
            on("Type your password into")
        }
        Action::Type { text, .. } => format!("{}: “{text}”", on("Type into")),
        Action::Key { keys, .. } => format!("Press {}", keys.join(" + ")),
        Action::Scroll { direction, .. } => {
            let way = match direction {
                crate::platform::ScrollDirection::Up => "up",
                crate::platform::ScrollDirection::Down => "down",
                crate::platform::ScrollDirection::Left => "left",
                crate::platform::ScrollDirection::Right => "right",
            };
            format!("{} {way}", on("Scroll"))
        }
        Action::Open { app, .. } => format!("Open {app}"),
        Action::Quit { app, .. } => format!("Quit {app}"),
        Action::Wait { .. } => "Wait a moment".into(),
        Action::Say { text } => text.clone(),
        Action::Done { summary } => summary.clone(),
    }
}

/// The marks for one Teach step: a halo on the target with the step's
/// number and what to do, or just the instruction when there is no target.
fn teach_scene(
    action: &Action,
    target: Option<&NumberedElement>,
    number: u32,
    platform: &dyn Platform,
) -> OverlayScene {
    let caption = teach_caption(action, target);
    let items = match target {
        Some(t) => vec![
            OverlayItem::Halo { rect: t.bounds },
            OverlayItem::Badge {
                at: Point::new(t.bounds.x, t.bounds.y),
                label: number.to_string(),
            },
            OverlayItem::Caption {
                at: Point::new(t.bounds.x, t.bounds.y + t.bounds.height + 12.0),
                text: caption,
            },
        ],
        None => {
            // No element to point at: say it near the top of the main display.
            let top = platform
                .displays()
                .ok()
                .and_then(|d| d.into_iter().find(|d| d.primary))
                .map_or(Point::new(80.0, 80.0), |d| {
                    Point::new(d.bounds.x + d.bounds.width / 2.0 - 140.0, d.bounds.y + 80.0)
                });
            vec![OverlayItem::Caption {
                at: top,
                text: format!("{number}. {caption}"),
            }]
        }
    };
    OverlayScene { items }
}

fn verb(a: &Action) -> &'static str {
    match a {
        Action::Click { .. } => "clicking",
        Action::Type { .. } => "typing",
        Action::Key { .. } => "pressing keys",
        Action::Open { .. } => "opening the app",
        Action::Quit { .. } => "quitting the app",
        _ => "that step",
    }
}

/// What was done, for the planner's history and the Juvo Bar. Leaves out
/// typed text: the field's new value is on screen when it may be shown.
fn describe(a: &Action, target: Option<&NumberedElement>) -> String {
    let on = |preposition: &str| match target {
        Some(t) => {
            let place = t
                .context
                .as_ref()
                .map_or(String::new(), |c| format!(" in \"{c}\""));
            format!(
                "{preposition}{} \"{}\"{place}",
                t.role.label(),
                t.name.trim()
            )
        }
        None => String::new(),
    };
    match a {
        Action::Click { .. } if target.is_some() => format!("Clicked {}", on("")),
        Action::Click { .. } => "Clicked a position on screen".into(),
        Action::Type { .. } => format!("Typed the text{}", on(" into ")),
        Action::Key { keys, .. } if keys.len() > 1 => format!("Pressed {}", keys.join("+")),
        Action::Key { .. } => "Pressed a key".into(),
        Action::Scroll { direction, .. } => {
            format!(
                "Scrolled {}{}",
                format!("{direction:?}").to_lowercase(),
                on(" in ")
            )
        }
        Action::Open { app, .. } => format!("Opened {app}"),
        Action::Quit { app, .. } => format!("Asked {app} to quit"),
        Action::Wait { .. } => "Waited".into(),
        Action::Say { text } => format!("Told the user: {text}"),
        Action::Done { .. } => "Finished".into(),
    }
}

/// What can be operated on a screen. When this changes the user is looking
/// at something new; a changed label or value is the same place.
fn controls(list: &ElementList) -> Vec<(&Role, &str)> {
    list.elements
        .iter()
        .filter(|e| !e.actions.is_empty())
        .map(|e| (&e.role, e.name.as_str()))
        .collect()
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

    /// The new element list, once it differs from `before` within the settle
    /// time.
    fn change_since(&self, before: &ElementList) -> Option<ElementList> {
        let before = before.render();
        let end = Instant::now() + self.settle;
        loop {
            if let Some(now) = self.snapshot().ok().filter(|l| l.render() != before) {
                return Some(now);
            }
            if Instant::now() >= end {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Teach mode: waits until the screen differs from `before`, which means
    /// the user did the step. `Ok(false)` when nothing happened in time.
    fn wait_for_user(&self, before: &str) -> Result<bool, TurnResult> {
        let end = Instant::now() + self.teach_wait;
        loop {
            if self.stop.run_state() == RunState::Stopped {
                return Err(TurnResult::Stopped);
            }
            if self.snapshot().is_ok_and(|l| l.render() != before) {
                return Ok(true);
            }
            if Instant::now() >= end {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(100));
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

    /// Replays a skill's steps without the planner. Each step finds its
    /// target on the screen as it is now and then goes the same way as any
    /// other action: guard, confirmation if needed, hands, audit. A step
    /// whose target does not show up ends the replay with `NeedsReplan`, so
    /// the caller can hand the request to the planner.
    pub fn run_skill(
        &self,
        steps: &[SkillStep],
        ctx: &mut GuardContext,
        events: &mut dyn FnMut(SessionEvent),
    ) -> TurnResult {
        for step in steps {
            match self.stop.run_state() {
                RunState::Stopped => return TurnResult::Stopped,
                RunState::Paused => return TurnResult::Paused,
                RunState::Running => {}
            }
            let action = match self.action_for(step) {
                Ok(a) => a,
                Err(r) => return r,
            };
            events(SessionEvent::Step {
                why: action.why().map(str::to_owned),
                target: step.target.as_ref().map(|t| t.name.clone()),
            });
            // The user said the skill's phrase, not this step: risky steps ask.
            match self.run_actions(InstantIntent::Actions(vec![action]), ctx, events, false) {
                Some(TurnResult::Done(_)) => {}
                Some(other) => return other,
                None => {
                    return TurnResult::NeedsReplan("a saved step could not be carried out".into())
                }
            }
        }
        TurnResult::Done("done".into())
    }

    /// The step's action for the screen as it is. The step before may have
    /// opened something, so the target gets a moment to appear.
    fn action_for(&self, step: &SkillStep) -> Result<Action, TurnResult> {
        if !step.is_targeted() {
            return Ok(step.action.clone());
        }
        let end = Instant::now() + self.settle.max(Duration::from_millis(300));
        loop {
            if self.stop.run_state() == RunState::Stopped {
                return Err(TurnResult::Stopped);
            }
            if let Some(action) = self.snapshot().ok().and_then(|list| step.on(&list)) {
                return Ok(action);
            }
            if Instant::now() >= end {
                let name = step.target.as_ref().map_or("", |t| t.name.as_str());
                return Err(TurnResult::NeedsReplan(format!(
                    "could not find \"{name}\""
                )));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Runs an instant intent without the planner. Returns `None` when the
    /// intent cannot run ("again" with nothing to repeat, or opening an app
    /// that does not exist), so the caller can fall back to the planner.
    ///
    /// The user's own words named these actions, so a risky one (closing a
    /// tab, quitting an app) runs without asking again.
    pub fn run_instant(
        &self,
        intent: InstantIntent,
        ctx: &mut GuardContext,
        events: &mut dyn FnMut(SessionEvent),
    ) -> Option<TurnResult> {
        self.run_actions(intent, ctx, events, true)
    }

    /// [`Self::run_instant`]; `user_said` is false for steps the user did
    /// not name themselves (a saved skill), which still ask before risky
    /// actions.
    fn run_actions(
        &self,
        intent: InstantIntent,
        ctx: &mut GuardContext,
        events: &mut dyn FnMut(SessionEvent),
        user_said: bool,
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
                            reason: reason.to_string(),
                        });
                        TurnResult::NeedsReplan(reason.to_string())
                    }
                });
            }
            InstantIntent::Again => vec![repeat_of(ctx.recent.last())?],
            InstantIntent::Actions(a) => a,
        };
        let summary = instant_summary(&actions);
        let (count, mut only_shown) = (actions.len(), 0);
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
                    // Asking "close the tab?" after "close tab" adds nothing.
                    // Password fields and raw input in Assist still ask.
                    let named_by_user =
                        user_said && matches!(pending.reason, ConfirmReason::Sensitive(_));
                    if !named_by_user {
                        events(SessionEvent::Confirming {
                            reason: format!("{:?}", pending.reason),
                        });
                        if !self.confirmer.confirm(&pending) {
                            events(SessionEvent::Cancelled);
                            self.record(&action, &list, ctx, None, AuditResult::Cancelled);
                            return Some(TurnResult::NeedsReplan(
                                "Not done: you did not say yes.".into(),
                            ));
                        }
                    }
                    pending.accept()
                }
                Verdict::ShowOnly { .. } => {
                    only_shown += 1;
                    continue;
                }
                Verdict::Deny(reason) => {
                    events(SessionEvent::Denied {
                        reason: reason.to_string(),
                    });
                    self.record(
                        &action,
                        &list,
                        ctx,
                        None,
                        AuditResult::Denied {
                            reason: reason.to_string(),
                        },
                    );
                    return Some(TurnResult::NeedsReplan(reason.to_string()));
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
                    let not_an_app = matches!(action, Action::Open { .. } | Action::Quit { .. })
                        && matches!(e, HandsError::Platform(PlatformError::NotFound(_)));
                    if not_an_app && step == 0 {
                        return None;
                    }
                    return Some(TurnResult::NeedsReplan(e.to_string()));
                }
            }
        }
        if count > 0 && only_shown == count {
            // Preview and Teach show; they never act.
            return Some(TurnResult::Done(format!(
                "{} Nothing was done in {:?} mode.",
                would_summary(&summary),
                ctx.mode
            )));
        }
        Some(TurnResult::Done(summary))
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
        let mut step = 0;
        // An earlier action of this turn led to a different screen, so the
        // planner has not seen what is there now.
        let mut moved_on = false;
        // Set while the turn has only talked or only shown steps; such a turn
        // has nothing new to look at, so it ends the task.
        let mut closing: Option<String> = None;

        // Judges and carries out one action; `Break` ends the turn.
        let mut act = |action: Action, line_ms: f64| -> ControlFlow<TurnResult> {
            ctx.run_state = self.stop.run_state();
            let target = match action.target() {
                Some(Target::Element { id }) => list.get(id),
                _ => None,
            };
            let target_name = target.map(|e| e.name.clone());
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
                Verdict::ShowOnly { target } if ctx.mode == Mode::Teach => {
                    // Teach: point at this one step, then wait for the user
                    // to do it before planning the next from the new screen.
                    let scene =
                        teach_scene(&action, target.as_ref(), ctx.steps_taken + 1, self.platform);
                    let _ = self.platform.show_overlay(&scene);
                    if let Some(t) = &target {
                        events(SessionEvent::Highlighted {
                            target: t.name.clone(),
                        });
                    }
                    self.record(&action, &list, ctx, None, AuditResult::Done);
                    let done = self.wait_for_user(&list.render());
                    let _ = self.platform.clear_overlay();
                    return ControlFlow::Break(match done {
                        Err(stopped) => stopped,
                        Ok(true) => {
                            ctx.steps_taken += 1;
                            ctx.recent.push(action);
                            TurnResult::LookAgain
                        }
                        Ok(false) => TurnResult::Done(
                            "I stopped showing the steps because nothing changed. Ask again to carry on.".into(),
                        ),
                    });
                }
                Verdict::ShowOnly { target } => {
                    if let Some(t) = target {
                        let _ = hands.show(&t);
                        events(SessionEvent::Highlighted {
                            target: t.name.clone(),
                        });
                    }
                    self.record(&action, &list, ctx, None, AuditResult::Done);
                    closing = Some("showed the steps".into());
                    return ControlFlow::Continue(());
                }
                Verdict::Confirm(pending) => {
                    events(SessionEvent::Confirming {
                        reason: format!("{:?}", pending.reason),
                    });
                    if self.confirmer.confirm(&pending)
                        && self.stop.run_state() == RunState::Running
                    {
                        self.record(&action, &list, ctx, None, AuditResult::Confirmed);
                        pending.accept()
                    } else {
                        events(SessionEvent::Cancelled);
                        self.record(&action, &list, ctx, None, AuditResult::Cancelled);
                        return ControlFlow::Break(TurnResult::NeedsReplan(
                            "Not done: you did not say yes.".into(),
                        ));
                    }
                }
                // Planned ahead for a screen it had not seen yet.
                Verdict::Deny(DenyReason::UnknownElement(_)) if step > 0 => {
                    return ControlFlow::Break(TurnResult::LookAgain);
                }
                Verdict::Deny(denied) => {
                    let reason = denied.to_string();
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
                    return ControlFlow::Break(match denied {
                        DenyReason::Stopped => TurnResult::Stopped,
                        DenyReason::Paused => TurnResult::Paused,
                        DenyReason::StepLimit | DenyReason::TimeLimit => {
                            TurnResult::LimitReached(reason)
                        }
                        _ => TurnResult::NeedsReplan(reason),
                    });
                }
            };
            let execute_start = Instant::now();
            let before = action.is_mutating().then(|| self.snapshot().ok()).flatten();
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
                        let after = self.change_since(b);
                        timing.effect_ms = ms_since(effect_start);
                        if let Some(after) = &after {
                            if controls(after) != controls(b) {
                                moved_on = true;
                                // This action, recorded below, belongs to
                                // the screen it left.
                                ctx.before_this_screen = ctx.recent.len() + 1;
                            }
                        } else {
                            events(SessionEvent::Timing(timing));
                            events(SessionEvent::Completed(describe(&action, target)));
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
                    if !matches!(action, Action::Done { .. }) {
                        events(SessionEvent::Completed(describe(&action, target)));
                        // Talk is not a step of the recipe, and does not spoil it.
                        if !matches!(action, Action::Say { .. }) {
                            events(SessionEvent::Recorded(SkillStep::record(&action, target)));
                        }
                    }
                    closing = match &o {
                        Outcome::Said(t) if step == 1 || closing.is_some() => Some(t.clone()),
                        _ => None,
                    };
                    match o {
                        // Claimed without having seen the new screen.
                        Outcome::Finished(s) if moved_on => {
                            return ControlFlow::Break(TurnResult::Unconfirmed(s));
                        }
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
                                    "\"{text}\" did not appear; go by what is on screen now"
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
                        HandsError::StaleTarget if step > 0 => TurnResult::LookAgain,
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
        match planned {
            Err(e) if e.is_lasting() => return TurnResult::ModelFailed(e.to_string()),
            Err(e) => return TurnResult::NeedsReplan(format!("planner failed: {e}")),
            Ok(_) => {}
        }
        match result {
            Some(r) => r,
            None => match closing {
                Some(summary) => TurnResult::Done(summary),
                None if step > 0 => TurnResult::LookAgain,
                None => TurnResult::NeedsReplan("nothing was planned".into()),
            },
        }
    }
}

#[cfg(test)]
mod tests;

/// "Opened Calculator." as what would have happened: "Would open Calculator."
fn would_summary(done: &str) -> String {
    let past = [
        ("Opened ", "open "),
        ("Scrolled ", "scroll "),
        ("Pressed ", "press "),
        ("Typed ", "type "),
    ];
    past.iter()
        .find_map(|(p, now)| {
            done.strip_prefix(p)
                .map(|rest| format!("Would {now}{rest}"))
        })
        .unwrap_or_else(|| "Shown only.".into())
}

/// What an instant command did, in a few words for the bar. Typed text is
/// not repeated.
fn instant_summary(actions: &[Action]) -> String {
    match actions {
        [Action::Open { app, .. }] => format!("Opened {app}."),
        [Action::Quit { app, .. }] => format!("Asked {app} to quit."),
        [Action::Scroll { direction, .. }] => {
            format!("Scrolled {}.", format!("{direction:?}").to_lowercase())
        }
        [Action::Key { keys, .. }] => format!("Pressed {}.", keys.join("+")),
        [Action::Type { .. }] => "Typed it.".into(),
        _ => "Done.".into(),
    }
}
