//! The conductor: takes what the user asked (spoken or typed), runs it
//! through the task loop on its own thread, and reports progress in the
//! shapes the Juvo Bar draws. It owns Stop, Pause and the confirm card's
//! answer, so those work while the model is busy.

use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;

use super::model::{GenRequest, GenStats, Model, ModelError};
use super::session::{Confirmer, Session, SessionEvent, TurnResult};
use super::task::{run_task, TaskResult};
use crate::action::{parse_chord, Action};
use crate::audit::AuditLog;
use crate::guard::{ConfirmReason, GuardContext, PendingConfirmation, RunState};
use crate::hands::{map_chord_for_os, Os};
use crate::mode::Mode;
use crate::platform::{AppId, Platform, TreeScope};
use crate::settings::Safety;
use crate::skills::{matching, Skill, SkillError, SkillStep};
use crate::stop::{is_stop_phrase, StopSwitch, StopToken};

/// What the bar shows. Mirrors `TaskUpdate` in `src/bar.ts`.
#[derive(Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TaskUpdate {
    Thinking {
        request: String,
    },
    Step {
        why: Option<String>,
        target: Option<String>,
    },
    Confirm {
        question: String,
        seconds: u32,
    },
    ConfirmClosed,
    Paused,
    Resumed,
    Note {
        text: String,
    },
    Finished {
        summary: String,
    },
    GaveUp {
        reason: String,
    },
    Stopped,
    Mode {
        mode: Mode,
    },
    /// `None`: everything stays on this device.
    Destination {
        cloud: Option<String>,
    },
    /// The task just finished can be saved as a skill of this many steps.
    SkillOffer {
        steps: usize,
    },
}

impl std::fmt::Debug for TaskUpdate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Updates carry the user's words and screen labels: print the kind only.
        let kind = match self {
            Self::Thinking { .. } => "Thinking",
            Self::Step { .. } => "Step",
            Self::Confirm { .. } => "Confirm",
            Self::ConfirmClosed => "ConfirmClosed",
            Self::Paused => "Paused",
            Self::Resumed => "Resumed",
            Self::Note { .. } => "Note",
            Self::Finished { .. } => "Finished",
            Self::GaveUp { .. } => "GaveUp",
            Self::Stopped => "Stopped",
            Self::Mode { .. } => "Mode",
            Self::Destination { .. } => "Destination",
            Self::SkillOffer { .. } => "SkillOffer",
        };
        f.write_str(kind)
    }
}

/// Settings the conductor works with.
#[derive(Debug, Clone, PartialEq)]
pub struct ConductorSettings {
    pub mode: Mode,
    pub autopilot_allowed: bool,
    pub limits: Safety,
    /// Focus Halo pause before each step (zero with reduce-motion).
    pub halo: Duration,
    /// How long a step's effect may take to show on screen.
    pub settle: Duration,
    /// Teach mode: how long to wait for the user to do the step shown.
    pub teach_wait: Duration,
    /// Private Window: the one app Juvo may see and act in, if set.
    pub private_app: Option<AppId>,
}

impl Default for ConductorSettings {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            autopilot_allowed: false,
            limits: Safety::default(),
            halo: Duration::from_millis(300),
            settle: Duration::from_millis(1_500),
            teach_wait: Duration::from_secs(120),
            private_app: None,
        }
    }
}

/// Gives the planner model, loading it on first use and keeping it; it is
/// asked before every request. The error is shown to
/// the user, so it says what they can do.
pub type ModelSource = Box<dyn Fn() -> Result<Arc<dyn Model>, String> + Send>;

fn clip(text: &str, max: usize) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    match flat.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &flat[..i]),
        None => flat,
    }
}

/// The confirm card's question: exactly what will happen if the user says yes.
pub fn confirm_question(pending: &PendingConfirmation) -> String {
    let target = pending.target();
    let named = target.map(|t| t.name.trim()).filter(|n| !n.is_empty());
    let on = |verb: &str| match named {
        Some(n) => format!("{verb} “{}”", clip(n, 60)),
        None => format!("{verb} here"),
    };
    let what = match pending.action() {
        Action::Click { .. } => on("Click"),
        // What goes into a password field is never shown.
        Action::Type { .. } if pending.reason == ConfirmReason::Credentials => on("Type into"),
        Action::Type { text, .. } => format!("{}: “{}”", on("Type into"), clip(text, 80)),
        Action::Key { keys, .. } => format!("Press {}", keys_as_pressed(keys, Os::current())),
        Action::Scroll { .. } => on("Scroll"),
        Action::Open { app, .. } => format!("Open {}", clip(app, 60)),
        Action::Wait { .. } | Action::Say { .. } | Action::Done { .. } => "Continue".to_owned(),
    };
    match &pending.reason {
        ConfirmReason::Credentials => format!("{what}? This is a password field."),
        ConfirmReason::NeedsRawInput => {
            format!("{what}? Juvo needs the real mouse or keyboard for this.")
        }
        ConfirmReason::Sensitive(why) => format!("{what}? ({why})"),
    }
}

/// The keys as they will really be pressed: on a Mac, Ctrl+W is pressed as
/// Cmd+W, so the card says "cmd + w".
pub fn keys_as_pressed(keys: &[String], os: Os) -> String {
    let swapped = parse_chord(keys)
        .map(|chord| map_chord_for_os(&chord, os) != chord)
        .unwrap_or(false);
    keys.iter()
        .map(|k| {
            if swapped && k.eq_ignore_ascii_case("ctrl") {
                "cmd"
            } else {
                k.as_str()
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

/// A spoken answer to the confirm card: `Some(true)` for yes, `Some(false)`
/// for no, `None` for anything else. English and Hindi; only short, clear
/// answers count, so a sentence that merely contains "yes" does nothing.
pub fn spoken_answer(text: &str) -> Option<bool> {
    let lowered: String = text
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || ('\u{0900}'..='\u{097F}').contains(&c) {
                c
            } else {
                ' '
            }
        })
        .flat_map(char::to_lowercase)
        .collect();
    let words: Vec<&str> = lowered
        .split_whitespace()
        .filter(|w| !matches!(*w, "juvo" | "जुवो" | "please"))
        .collect();
    const YES: &[&[&str]] = &[
        &["yes"],
        &["yeah"],
        &["yep"],
        &["do", "it"],
        &["go", "ahead"],
        &["confirm"],
        &["ok"],
        &["okay"],
        &["yes", "do", "it"],
        &["yes", "go", "ahead"],
        &["haan"],
        &["han"],
        &["ha"],
        &["हाँ"],
        &["हां"],
        &["हा"],
        &["haan", "karo"],
        &["हाँ", "करो"],
        &["हां", "करो"],
        &["कर", "दो"],
        &["kar", "do"],
        &["theek", "hai"],
        &["ठीक", "है"],
    ];
    const NO: &[&[&str]] = &[
        &["no"],
        &["nope"],
        &["cancel"],
        &["don", "t"],
        &["dont"],
        &["do", "not"],
        &["no", "don", "t"],
        &["never", "mind"],
        &["nahi"],
        &["nahin"],
        &["नहीं"],
        &["नही"],
        &["mat", "karo"],
        &["मत", "करो"],
        &["रहने", "दो"],
        &["rehne", "do"],
    ];
    if YES.contains(&words.as_slice()) {
        Some(true)
    } else if NO.contains(&words.as_slice()) {
        Some(false)
    } else {
        None
    }
}

/// The confirm card: waits for the user's answer, the countdown or Stop.
struct Card {
    waiting: Mutex<Option<Sender<bool>>>,
    stop: StopToken,
    notify: Arc<dyn Fn(TaskUpdate) + Send + Sync>,
}

impl Card {
    fn is_open(&self) -> bool {
        self.waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    fn answer(&self, yes: bool) {
        if let Some(tx) = self
            .waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = tx.send(yes);
        }
    }
}

impl Confirmer for Card {
    fn confirm(&self, pending: &PendingConfirmation, countdown: Duration) -> bool {
        let (tx, rx) = mpsc::channel();
        *self.waiting.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        (self.notify)(TaskUpdate::Confirm {
            question: confirm_question(pending),
            seconds: countdown.as_secs() as u32,
        });
        let end = Instant::now() + countdown;
        let yes = loop {
            if self.stop.is_stopped() {
                break false;
            }
            let left = end.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left.min(Duration::from_millis(50))) {
                Ok(yes) => break yes,
                // No answer in time means no.
                Err(RecvTimeoutError::Timeout) if left.is_zero() => break false,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break false,
            }
        };
        self.waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        (self.notify)(TaskUpdate::ConfirmClosed);
        yes
    }
}

/// Stands in when no planner model can be loaded, so commands that need no
/// model (volume, open an app, scroll) still work.
struct NoModel(String);

impl Model for NoModel {
    fn name(&self) -> &str {
        "none"
    }

    fn supports_vision(&self) -> bool {
        false
    }

    fn generate(
        &self,
        _: &GenRequest,
        _: &mut dyn FnMut(&str) -> std::ops::ControlFlow<()>,
    ) -> Result<GenStats, ModelError> {
        Err(ModelError::Backend(self.0.clone()))
    }
}

enum Job {
    Request(String),
    Resume,
    Quit,
}

struct Shared {
    platform: Arc<dyn Platform>,
    stop: Arc<StopSwitch>,
    card: Card,
    mode: Mutex<Mode>,
    private_app: Mutex<Option<AppId>>,
    notes: Mutex<Vec<String>>,
    recent: Mutex<Vec<String>>,
    skills: Mutex<Vec<Skill>>,
    /// The last finished task, if it can be saved as a skill: the request
    /// and its steps.
    offer: Mutex<Option<(String, Vec<SkillStep>)>>,
    notify: Arc<dyn Fn(TaskUpdate) + Send + Sync>,
}

/// Runs requests one at a time until dropped.
pub struct Conductor {
    shared: Arc<Shared>,
    tx: Sender<Job>,
    thread: Option<JoinHandle<()>>,
}

impl Conductor {
    /// `on_update` is called from the conductor's threads, in order.
    pub fn start(
        platform: Arc<dyn Platform>,
        model: ModelSource,
        settings: ConductorSettings,
        audit: Option<AuditLog>,
        on_update: impl Fn(TaskUpdate) + Send + Sync + 'static,
    ) -> std::io::Result<Self> {
        let notify: Arc<dyn Fn(TaskUpdate) + Send + Sync> = Arc::new(on_update);
        let token = StopToken::new();
        let stop = Arc::new(StopSwitch::new(
            token.clone(),
            Duration::from_millis(settings.limits.stop_double_esc_ms.into()),
        ));
        // Stop also lets go of anything Juvo holds and clears its drawings.
        let cleanup = platform.clone();
        stop.set_on_stop(move || {
            let _ = cleanup.release_all();
            let _ = cleanup.clear_overlay();
        });
        // Esc twice stops; any other input while Juvo acts pauses. Without
        // the monitor (permission missing) the Stop button still works.
        let _ = stop.install(platform.as_ref());
        let shared = Arc::new(Shared {
            platform,
            stop,
            card: Card {
                waiting: Mutex::new(None),
                stop: token,
                notify: notify.clone(),
            },
            mode: Mutex::new(settings.mode),
            private_app: Mutex::new(settings.private_app.clone()),
            notes: Mutex::new(Vec::new()),
            recent: Mutex::new(Vec::new()),
            skills: Mutex::new(Vec::new()),
            offer: Mutex::new(None),
            notify,
        });
        (shared.notify)(TaskUpdate::Mode {
            mode: settings.mode,
        });
        (shared.notify)(TaskUpdate::Destination { cloud: None });
        let (tx, rx) = mpsc::channel();
        let worker = shared.clone();
        let thread = std::thread::Builder::new()
            .name("juvo-conductor".into())
            .spawn(move || {
                // The task that was paused, to carry on with.
                let mut paused: Option<(String, (GuardContext, TreeScope))> = None;
                for job in rx {
                    let (request, ctx) = match job {
                        Job::Quit => return,
                        Job::Request(request) => (request, None),
                        Job::Resume => match paused.take() {
                            Some((request, ctx)) => (request, Some(ctx)),
                            None => continue,
                        },
                    };
                    // Asked every time, so a change of model in the settings
                    // is used by the next request; the source keeps what it
                    // loaded.
                    let model = model().unwrap_or_else(|why| Arc::new(NoModel(why)));
                    paused = worker.run(&request, ctx, model.as_ref(), &settings, audit.as_ref());
                }
            })?;
        Ok(Self {
            shared,
            tx,
            thread: Some(thread),
        })
    }

    /// A new request. "Juvo, stop" stops at once instead of waiting its turn,
    /// and while the confirm card is open, "yes" or "no" answers it.
    pub fn request(&self, text: &str) {
        if is_stop_phrase(text) {
            self.stop();
        } else if self.shared.card.is_open() {
            // Anything else said while Juvo is asking is not a new task.
            if let Some(yes) = spoken_answer(text) {
                self.answer(yes);
            }
        } else if !text.trim().is_empty() {
            let _ = self.tx.send(Job::Request(text.trim().to_owned()));
        }
    }

    /// The user's answer to the confirm card.
    pub fn answer(&self, yes: bool) {
        self.shared.card.answer(yes);
    }

    /// Carries on after a pause.
    pub fn resume(&self) {
        let _ = self.tx.send(Job::Resume);
    }

    /// Stops everything now.
    pub fn stop(&self) {
        self.shared.stop.stop();
    }

    pub fn set_mode(&self, mode: Mode) {
        *self.shared.mode.lock().unwrap_or_else(|e| e.into_inner()) = mode;
        (self.shared.notify)(TaskUpdate::Mode { mode });
    }

    /// Private Window: limits Juvo to one app, or with `None` lifts the
    /// limit. Used from the next request on.
    pub fn set_private_app(&self, app: Option<AppId>) {
        *self
            .shared
            .private_app
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = app;
    }

    /// What the user asked Juvo to remember. Given to the planner from
    /// the next request on.
    pub fn set_notes(&self, notes: Vec<String>) {
        *self.shared.notes.lock().unwrap_or_else(|e| e.into_inner()) = notes;
    }

    /// The user's recent requests, oldest first. Given to the planner
    /// from the next request on.
    pub fn set_recent(&self, recent: Vec<String>) {
        *self.shared.recent.lock().unwrap_or_else(|e| e.into_inner()) = recent;
    }

    /// The user's saved skills. A request that is one of their phrases
    /// replays the skill instead of asking the planner.
    pub fn set_skills(&self, skills: Vec<Skill>) {
        *self.shared.skills.lock().unwrap_or_else(|e| e.into_inner()) = skills;
    }

    /// Makes a skill of the task that was just offered ("Save as Skill").
    /// The caller stores it. The offer is used up.
    pub fn skill_from_offer(&self, name: &str) -> Result<Skill, SkillError> {
        let mut offer = self.shared.offer.lock().unwrap_or_else(|e| e.into_inner());
        let (request, steps) = offer.clone().ok_or(SkillError::Steps)?;
        let skill = Skill::new(name, &request, steps)?;
        *offer = None;
        Ok(skill)
    }

    pub fn mode(&self) -> Mode {
        *self.shared.mode.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for Conductor {
    fn drop(&mut self) {
        self.shared.stop.stop();
        let _ = self.tx.send(Job::Quit);
        if let Some(t) = self.thread.take() {
            if t.thread().id() != std::thread::current().id() {
                let _ = t.join();
            }
        }
    }
}

impl Shared {
    /// A fresh guard context aimed at the app the user is working in, and
    /// where to read the screen. Juvo's own window is never the target: when
    /// it is in front (a typed request), the app behind it is.
    fn context(&self, settings: &ConductorSettings) -> (GuardContext, TreeScope) {
        let mode = *self.mode.lock().unwrap_or_else(|e| e.into_inner());
        let mut ctx = GuardContext::new(mode, settings.limits.clone());
        ctx.autopilot_allowed = settings.autopilot_allowed;
        let own = std::process::id();
        let windows = self.platform.windows().unwrap_or_default();
        let focused = windows.iter().find(|w| w.focused);
        let target = focused
            .filter(|w| w.pid != own)
            .or_else(|| windows.iter().find(|w| w.pid != own));
        let private = self
            .private_app
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(app) = private {
            // Only that app is looked at, in front or not. Without a window
            // of it there is no target, and the guard then refuses.
            if let Some(w) = windows.iter().find(|w| w.app == app && w.pid != own) {
                ctx.target_app = Some(w.app.clone());
                ctx.target_pid = Some(w.pid);
                ctx.target_elevated = w.elevated;
            }
            ctx.private_app = Some(app.clone());
            return (ctx, TreeScope::App(app));
        }
        let mut scope = TreeScope::FocusedWindow;
        if let Some(w) = target {
            ctx.target_app = Some(w.app.clone());
            ctx.target_pid = Some(w.pid);
            ctx.target_elevated = w.elevated;
            if focused.is_some_and(|f| f.pid == own) {
                scope = TreeScope::App(w.app.clone());
            }
        }
        (ctx, scope)
    }

    /// Runs one request. Returns it, with its progress, if it was paused.
    fn run(
        &self,
        request: &str,
        resumed: Option<(GuardContext, TreeScope)>,
        model: &dyn Model,
        settings: &ConductorSettings,
        audit: Option<&AuditLog>,
    ) -> Option<(String, (GuardContext, TreeScope))> {
        let notify = &self.notify;
        let (mut ctx, scope) = match resumed {
            Some(ctx) => {
                notify(TaskUpdate::Resumed);
                ctx
            }
            None => {
                notify(TaskUpdate::Thinking {
                    request: request.to_owned(),
                });
                self.context(settings)
            }
        };
        let notes = self.notes.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let recent = self
            .recent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let session = Session {
            platform: self.platform.as_ref(),
            model,
            stop: self.stop.clone(),
            confirmer: &self.card,
            audit,
            scope: scope.clone(),
            halo: settings.halo,
            use_grammar: true,
            settle: settings.settle,
            decider: None,
            teach_wait: settings.teach_wait,
            notes: &notes,
            recent: &recent,
        };
        // A new request replaces the offer to save the one before.
        *self.offer.lock().unwrap_or_else(|e| e.into_inner()) = None;
        // One of the user's skills? Then replay it; the planner is only
        // asked if its steps do not fit the screen.
        let skill = {
            let skills = self.skills.lock().unwrap_or_else(|e| e.into_inner());
            matching(&skills, request).cloned()
        };
        if let Some(skill) = skill {
            let replay = session.run_skill(&skill.steps, &mut ctx, &mut |event| {
                if let SessionEvent::Step { why, target } = event {
                    notify(TaskUpdate::Step { why, target });
                }
            });
            match replay {
                TurnResult::Done(_) => {
                    notify(TaskUpdate::Finished {
                        summary: format!("Done: {}.", skill.name),
                    });
                    return None;
                }
                TurnResult::Stopped => {
                    notify(TaskUpdate::Stopped);
                    return None;
                }
                TurnResult::Paused => {
                    notify(TaskUpdate::Paused);
                    return Some((request.to_owned(), (ctx, scope)));
                }
                _ => notify(TaskUpdate::Note {
                    text: format!(
                        "The saved steps for “{}” did not fit this screen, so I am working it out.",
                        skill.name
                    ),
                }),
            }
        }
        // The steps carried out, as a recipe; `None` once one of them
        // cannot be repeated from a recipe.
        let mut recipe: Option<Vec<SkillStep>> = Some(Vec::new());
        let outcome = run_task(&session, request, &mut ctx, &mut |event| match event {
            SessionEvent::Step { why, target } => notify(TaskUpdate::Step { why, target }),
            SessionEvent::Said(text) => notify(TaskUpdate::Note { text }),
            SessionEvent::ModeChanged(mode) => {
                *self.mode.lock().unwrap_or_else(|e| e.into_inner()) = mode;
                notify(TaskUpdate::Mode { mode });
            }
            SessionEvent::Recorded(step) => match (recipe.as_mut(), step) {
                (Some(steps), Some(step)) => steps.push(step),
                _ => recipe = None,
            },
            // The card reports confirmations itself; the rest is not for the bar.
            SessionEvent::Confirming { .. }
            | SessionEvent::Cancelled
            | SessionEvent::Denied { .. }
            | SessionEvent::Highlighted { .. }
            | SessionEvent::Finished(_)
            | SessionEvent::Timing(_)
            | SessionEvent::Completed(_) => {}
        });
        // Worth saving: it worked first time, took more than one step, and
        // every step can be found again by name.
        let clean = matches!(outcome.result, TaskResult::Done(_))
            && outcome.replans == 0
            && !outcome.used_instant;
        let offer = recipe
            .filter(|steps| clean && steps.len() >= 2 && steps.len() <= crate::skills::MAX_STEPS);
        // A stop wins over whatever the interrupted task reports.
        let stopped = self.stop.run_state() == RunState::Stopped;
        match outcome.result {
            TaskResult::Done(summary) => {
                notify(TaskUpdate::Finished { summary });
                if let Some(steps) = offer {
                    let count = steps.len();
                    *self.offer.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some((request.to_owned(), steps));
                    notify(TaskUpdate::SkillOffer { steps: count });
                }
            }
            _ if stopped => notify(TaskUpdate::Stopped),
            TaskResult::Stopped => notify(TaskUpdate::Stopped),
            TaskResult::GaveUp(reason) => notify(TaskUpdate::GaveUp { reason }),
            TaskResult::Paused => {
                notify(TaskUpdate::Paused);
                return Some((request.to_owned(), (ctx, scope)));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests;
