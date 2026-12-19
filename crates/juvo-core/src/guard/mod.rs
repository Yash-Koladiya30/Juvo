//! Safety policy. Every action passes through [`Guard::check`] before
//! `hands` may run it.
//!
//! The guarantee is structural: `hands` only accepts an [`Approval`], which
//! can only be created here (directly, or from a [`PendingConfirmation`] the
//! user accepted) and which carries the exact action that was approved.

pub mod rules;

use std::time::{Duration, Instant};

use crate::action::{Action, Target};
use crate::eyes::NumberedElement;
use crate::mode::Mode;
use crate::platform::{AppId, Role};
use crate::settings::Safety;

/// How long an approval stays valid before `hands` must refuse it.
pub const APPROVAL_TTL: Duration = Duration::from_secs(15);

/// Whether Juvo may act at all right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RunState {
    #[default]
    Running,
    /// The user touched the mouse or keyboard.
    Paused,
    /// Esc twice or "Juvo, stop".
    Stopped,
}

/// Everything the guard needs to judge one action.
#[derive(Debug, Clone)]
pub struct GuardContext {
    pub mode: Mode,
    pub autopilot_allowed: bool,
    pub run_state: RunState,
    /// Private Window mode: the only app Juvo may see or touch.
    pub private_app: Option<AppId>,
    /// App the action would land in (focused app, or the target's app).
    pub target_app: Option<AppId>,
    /// The target window runs elevated (admin); Juvo cannot act there.
    pub target_elevated: bool,
    /// Process of the target window, when input can be sent to it alone.
    pub target_pid: Option<u32>,
    /// Steps already taken in this task.
    pub steps_taken: u32,
    pub task_started: Instant,
    pub limits: Safety,
    /// Actions already carried out in this task, oldest first.
    pub recent: Vec<Action>,
    /// How many of `recent` happened before the current screen appeared.
    /// Element numbers restart on every screen, so only later actions can be
    /// repeats of the same step. The step limit still bounds every task.
    pub before_this_screen: usize,
}

impl GuardContext {
    pub fn new(mode: Mode, limits: Safety) -> Self {
        Self {
            mode,
            autopilot_allowed: false,
            run_state: RunState::Running,
            private_app: None,
            target_app: None,
            target_elevated: false,
            target_pid: None,
            steps_taken: 0,
            task_started: Instant::now(),
            limits,
            recent: Vec::new(),
            before_this_screen: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DenyReason {
    Stopped,
    Paused,
    /// Preview and Teach never act.
    ModeForbids(Mode),
    CoordinatesNeedAutopilot,
    OutsidePrivateWindow,
    ElevatedWindow,
    UnknownElement(u32),
    StepLimit,
    TimeLimit,
    /// The same changing action was just done twice; doing it again is
    /// almost always a loop.
    Repeated,
    /// Rejected by a safety rule (named for the user).
    Rule(String),
}

impl std::fmt::Display for DenyReason {
    /// Plain words for the Juvo Bar and for the planner's next attempt.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DenyReason::Stopped => write!(f, "Juvo was stopped"),
            DenyReason::Paused => write!(f, "Juvo is paused"),
            DenyReason::ModeForbids(m) => write!(f, "{m:?} mode only shows steps"),
            DenyReason::CoordinatesNeedAutopilot => {
                write!(f, "clicking a bare screen position needs Autopilot")
            }
            DenyReason::OutsidePrivateWindow => {
                write!(f, "that is outside the Private Window app")
            }
            DenyReason::ElevatedWindow => write!(f, "that window runs as administrator"),
            DenyReason::UnknownElement(id) => write!(f, "there is no element {id} on screen"),
            DenyReason::StepLimit => write!(f, "the step limit was reached"),
            DenyReason::TimeLimit => write!(f, "the time limit was reached"),
            DenyReason::Repeated => {
                write!(f, "that step was already done twice, try a different one")
            }
            DenyReason::Rule(why) => write!(f, "{why} is not allowed"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmReason {
    /// Assist mode, but this needs the real keyboard or mouse.
    NeedsRawInput,
    /// Typing into a password or other secure field.
    Credentials,
    /// A sensitive action (send, delete, pay, close…), named for the user.
    Sensitive(String),
}

/// An action the guard allowed. Only constructible inside `guard`.
#[derive(Debug, Clone, PartialEq)]
pub struct Approval {
    action: Action,
    target: Option<NumberedElement>,
    issued: Instant,
    /// Raw input was explicitly allowed for this one action.
    raw_input_allowed: bool,
    /// Input may be sent to this process only (pointer and focus untouched).
    targeted_pid: Option<u32>,
}

impl Approval {
    fn new(action: Action, target: Option<NumberedElement>, raw_input_allowed: bool) -> Self {
        Self {
            action,
            target,
            issued: Instant::now(),
            raw_input_allowed,
            targeted_pid: None,
        }
    }

    fn with_targeted(mut self, pid: Option<u32>) -> Self {
        self.targeted_pid = pid;
        self
    }

    pub fn targeted_pid(&self) -> Option<u32> {
        self.targeted_pid
    }

    pub fn action(&self) -> &Action {
        &self.action
    }

    /// The resolved element target, when the action names one.
    pub fn target(&self) -> Option<&NumberedElement> {
        self.target.as_ref()
    }

    pub fn raw_input_allowed(&self) -> bool {
        self.raw_input_allowed
    }

    pub fn is_expired(&self) -> bool {
        self.issued.elapsed() > APPROVAL_TTL
    }

    /// Turns this approval back into a confirmation request. Always the
    /// stricter direction, so any checker may do it (e.g. a risk decision).
    pub fn require_confirmation(self, reason: ConfirmReason) -> PendingConfirmation {
        PendingConfirmation {
            reason,
            raw_needed: self.raw_input_allowed,
            targeted_pid: self.targeted_pid,
            action: self.action,
            target: self.target,
        }
    }
}

/// An action waiting for the user's yes/no on the confirm card.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingConfirmation {
    pub reason: ConfirmReason,
    action: Action,
    target: Option<NumberedElement>,
    /// Accepting also allows raw input for this one action.
    raw_needed: bool,
    targeted_pid: Option<u32>,
}

impl PendingConfirmation {
    pub fn action(&self) -> &Action {
        &self.action
    }

    /// The element the action is aimed at, for the confirm card.
    pub fn target(&self) -> Option<&NumberedElement> {
        self.target.as_ref()
    }

    /// The user said yes. Turns into an approval for exactly this action.
    pub fn accept(self) -> Approval {
        Approval::new(self.action, self.target, self.raw_needed).with_targeted(self.targeted_pid)
    }
}

/// A system command (volume, lock…) the guard allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemApproval {
    command: crate::platform::SystemCommand,
}

impl SystemApproval {
    pub fn command(&self) -> crate::platform::SystemCommand {
        self.command
    }
}

/// What the guard decided.
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Allow(Approval),
    Confirm(PendingConfirmation),
    /// Preview/Teach: highlight or explain the target, change nothing.
    ShowOnly {
        target: Option<NumberedElement>,
    },
    Deny(DenyReason),
}

/// Stateless policy; all state comes in through [`GuardContext`].
#[derive(Debug, Default, Clone)]
pub struct Guard;

impl Guard {
    pub fn new() -> Self {
        Self
    }

    /// Judges a system command. These change no app content, but still
    /// respect stop/pause and never run in Preview or Teach.
    pub fn check_system(
        &self,
        command: crate::platform::SystemCommand,
        ctx: &GuardContext,
    ) -> Result<SystemApproval, DenyReason> {
        match ctx.run_state {
            RunState::Stopped => Err(DenyReason::Stopped),
            RunState::Paused => Err(DenyReason::Paused),
            RunState::Running if matches!(ctx.mode, Mode::Preview | Mode::Teach) => {
                Err(DenyReason::ModeForbids(ctx.mode))
            }
            RunState::Running => Ok(SystemApproval { command }),
        }
    }

    /// Judges one action. `resolve` looks up numbered element IDs in the
    /// current snapshot.
    pub fn check<'a>(
        &self,
        action: &Action,
        ctx: &GuardContext,
        resolve: impl Fn(u32) -> Option<&'a NumberedElement>,
    ) -> Verdict {
        match ctx.run_state {
            RunState::Stopped => return Verdict::Deny(DenyReason::Stopped),
            RunState::Paused => return Verdict::Deny(DenyReason::Paused),
            RunState::Running => {}
        }
        // Talking and finishing never touch other apps.
        if matches!(action, Action::Say { .. } | Action::Done { .. }) {
            return Verdict::Allow(Approval::new(action.clone(), None, false));
        }
        let target = match action.target() {
            Some(Target::Element { id }) => match resolve(id) {
                Some(el) => Some(el.clone()),
                None => return Verdict::Deny(DenyReason::UnknownElement(id)),
            },
            _ => None,
        };
        if matches!(ctx.mode, Mode::Preview | Mode::Teach) {
            return if matches!(action, Action::Wait { .. }) {
                Verdict::Allow(Approval::new(action.clone(), None, false))
            } else {
                Verdict::ShowOnly { target }
            };
        }
        let rule = rules::evaluate(action, target.as_ref());
        if let Some(rules::RuleVerdict::Deny(why)) = &rule {
            return Verdict::Deny(DenyReason::Rule(why.clone()));
        }
        let here = ctx.recent.get(ctx.before_this_screen..).unwrap_or(&[]);
        if action.is_mutating()
            && here.len() >= 2
            && here[here.len() - 2..].iter().all(|a| a == action)
        {
            return Verdict::Deny(DenyReason::Repeated);
        }
        if ctx.steps_taken >= ctx.limits.max_steps {
            return Verdict::Deny(DenyReason::StepLimit);
        }
        if ctx.task_started.elapsed() > Duration::from_secs(ctx.limits.task_timeout_secs.into()) {
            return Verdict::Deny(DenyReason::TimeLimit);
        }
        if let Some(private) = &ctx.private_app {
            let opens_other = matches!(
                action,
                Action::Open { app, .. } | Action::Quit { app, .. }
                    if !app.eq_ignore_ascii_case(&private.0)
            );
            if ctx.target_app.as_ref() != Some(private) || opens_other {
                return Verdict::Deny(DenyReason::OutsidePrivateWindow);
            }
        }
        if ctx.target_elevated && action.is_mutating() {
            return Verdict::Deny(DenyReason::ElevatedWindow);
        }
        let autopilot = ctx.mode == Mode::Autopilot && ctx.autopilot_allowed;
        if matches!(action.target(), Some(Target::Point { .. })) && !autopilot {
            return Verdict::Deny(DenyReason::CoordinatesNeedAutopilot);
        }
        let input_needed = !autopilot && needs_raw_input(action, target.as_ref());
        // Assist can still act without taking the pointer by sending input
        // to the target process alone, when that process is known.
        let targeted_pid = if input_needed { ctx.target_pid } else { None };
        let raw_needed = input_needed && targeted_pid.is_none();
        let reason = match rule {
            Some(rules::RuleVerdict::Confirm(why)) => Some(ConfirmReason::Sensitive(why)),
            _ => confirmation_reason(action, target.as_ref(), raw_needed),
        };
        if let Some(reason) = reason {
            return Verdict::Confirm(PendingConfirmation {
                reason,
                action: action.clone(),
                target,
                // Autopilot already allows raw input; a yes must not take it away.
                raw_needed: raw_needed || autopilot,
                targeted_pid,
            });
        }
        Verdict::Allow(Approval::new(action.clone(), target, autopilot).with_targeted(targeted_pid))
    }
}

/// Core confirmation rules. Sensitive-action rules are added in `rules`.
fn confirmation_reason(
    action: &Action,
    target: Option<&NumberedElement>,
    raw_needed: bool,
) -> Option<ConfirmReason> {
    let secure_target = target.is_some_and(|t| t.states.secure || t.role == Role::SecureField);
    if matches!(action, Action::Type { .. }) && secure_target {
        return Some(ConfirmReason::Credentials);
    }
    if raw_needed {
        return Some(ConfirmReason::NeedsRawInput);
    }
    None
}

/// Whether the action can only be done with synthetic mouse/keyboard input.
fn needs_raw_input(action: &Action, target: Option<&NumberedElement>) -> bool {
    use crate::platform::ElementActionKind as K;
    match action {
        Action::Key { .. } => true,
        Action::Click { .. } => target.and_then(NumberedElement::click_action).is_none(),
        Action::Type {
            target: Some(_), ..
        } => !target.is_some_and(|t| t.actions.contains(&K::SetValue)),
        Action::Type { target: None, .. } => true,
        Action::Scroll { .. } => !target.is_some_and(|t| t.actions.contains(&K::Scroll)),
        _ => false,
    }
}

#[cfg(test)]
mod tests;
