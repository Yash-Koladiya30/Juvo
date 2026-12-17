//! A shared stop signal checked by long-running work (waits, typing, plans).
//! The Esc-twice / "Juvo, stop" detector sets it (see `StopSwitch`, M1).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone, Default)]
pub struct StopToken(Arc<AtomicBool>);

impl StopToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    /// Clears the signal for a new task.
    pub fn reset(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clones_share_state() {
        let a = StopToken::new();
        let b = a.clone();
        assert!(!b.is_stopped());
        a.stop();
        assert!(b.is_stopped());
        b.reset();
        assert!(!a.is_stopped());
    }
}

// ---- StopSwitch -----------------------------------------------------------

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::guard::RunState;
use crate::platform::{PlatformResult, UserInputEvent, UserInputKind, UserInputMonitor};

type OnStop = Box<dyn Fn() + Send + Sync>;

struct Inner {
    run_state: RunState,
    acting: bool,
    last_escape: Option<Instant>,
}

/// Turns real user input into Stop (Esc twice) and Pause (anything else
/// while Juvo is acting). Install it as the platform's input listener.
pub struct StopSwitch {
    inner: Mutex<Inner>,
    token: StopToken,
    double_escape: Duration,
    on_stop: Mutex<Option<OnStop>>,
}

impl StopSwitch {
    pub fn new(token: StopToken, double_escape: Duration) -> Self {
        Self {
            inner: Mutex::new(Inner {
                run_state: RunState::Running,
                acting: false,
                last_escape: None,
            }),
            token,
            double_escape,
            on_stop: Mutex::new(None),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Called once on every stop, e.g. to release held keys and clear overlays.
    pub fn set_on_stop(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.on_stop.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(f));
    }

    pub fn token(&self) -> StopToken {
        self.token.clone()
    }

    pub fn run_state(&self) -> RunState {
        self.lock().run_state
    }

    /// A new task begins: clear any previous stop or pause.
    pub fn start_task(&self) {
        let mut i = self.lock();
        i.run_state = RunState::Running;
        i.last_escape = None;
        self.token.reset();
    }

    /// Juvo is (or stops) acting on the screen. Input only pauses while acting.
    pub fn set_acting(&self, acting: bool) {
        self.lock().acting = acting;
    }

    /// Resume after a pause. Has no effect after a stop.
    pub fn resume(&self) {
        let mut i = self.lock();
        if i.run_state == RunState::Paused {
            i.run_state = RunState::Running;
        }
    }

    /// Stops everything now (Esc twice, "Juvo, stop", the Stop button).
    pub fn stop(&self) {
        {
            let mut i = self.lock();
            if i.run_state == RunState::Stopped {
                return;
            }
            i.run_state = RunState::Stopped;
            i.acting = false;
        }
        self.token.stop();
        if let Some(f) = self
            .on_stop
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            f();
        }
    }

    pub fn on_user_input(&self, event: UserInputEvent) {
        let stop_now = {
            let mut i = self.lock();
            let double = event.kind == UserInputKind::Escape
                && i.last_escape
                    .is_some_and(|t| event.at.saturating_duration_since(t) <= self.double_escape);
            if event.kind == UserInputKind::Escape {
                i.last_escape = if double { None } else { Some(event.at) };
            }
            if !double && i.acting && i.run_state == RunState::Running {
                i.run_state = RunState::Paused;
            }
            double
        };
        if stop_now {
            self.stop();
        }
    }

    /// Registers this switch as the platform's user-input listener.
    pub fn install(
        self: &std::sync::Arc<Self>,
        monitor: &dyn UserInputMonitor,
    ) -> PlatformResult<()> {
        let me = std::sync::Arc::clone(self);
        monitor.set_user_input_listener(Box::new(move |e| me.on_user_input(e)))
    }
}

/// Whether a transcript is a spoken stop command ("Juvo, stop", "stop",
/// "Juvo cancel", "रुको", "बंद करो" …).
pub fn is_stop_phrase(transcript: &str) -> bool {
    let t: String = transcript
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c.is_whitespace() || is_devanagari_mark(c) {
                c
            } else {
                ' '
            }
        })
        .flat_map(char::to_lowercase)
        .collect();
    let words: Vec<&str> = t
        .split_whitespace()
        .filter(|w| !matches!(*w, "hey" | "please" | "ok" | "okay"))
        .collect();
    let stop_words = [
        "stop",
        "cancel",
        "halt",
        "abort",
        "रुको",
        "रुकिए",
        "बंद",
        "रोको",
    ];
    let names = ["juvo", "जुवो"];
    let has_stop = words.iter().any(|w| stop_words.contains(w));
    let rest: Vec<&&str> = words
        .iter()
        .filter(|w| {
            !stop_words.contains(w)
                && !names.contains(w)
                && !matches!(**w, "करो" | "now" | "it" | "जाओ")
        })
        .collect();
    // Only short commands count, so "stop the music playing in Spotify" is a task.
    has_stop && rest.is_empty()
}

fn is_devanagari_mark(c: char) -> bool {
    ('\u{0900}'..='\u{097F}').contains(&c)
}

#[cfg(test)]
mod switch_tests {
    use super::*;
    use crate::platform::fake::FakePlatform;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn ev(kind: UserInputKind, at: Instant) -> UserInputEvent {
        UserInputEvent { kind, at }
    }

    fn switch() -> Arc<StopSwitch> {
        Arc::new(StopSwitch::new(
            StopToken::new(),
            Duration::from_millis(600),
        ))
    }

    #[test]
    fn double_escape_stops_and_runs_cleanup_once() {
        let s = switch();
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        s.set_on_stop(move || {
            c.fetch_add(1, Ordering::SeqCst);
        });
        let t0 = Instant::now();
        s.on_user_input(ev(UserInputKind::Escape, t0));
        assert_eq!(s.run_state(), RunState::Running);
        s.on_user_input(ev(UserInputKind::Escape, t0 + Duration::from_millis(300)));
        assert_eq!(s.run_state(), RunState::Stopped);
        assert!(s.token().is_stopped());
        s.stop();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn slow_escapes_do_not_stop() {
        let s = switch();
        let t0 = Instant::now();
        s.on_user_input(ev(UserInputKind::Escape, t0));
        s.on_user_input(ev(UserInputKind::Escape, t0 + Duration::from_millis(900)));
        assert_eq!(s.run_state(), RunState::Running);
        // The second press starts a new window.
        s.on_user_input(ev(UserInputKind::Escape, t0 + Duration::from_millis(1200)));
        assert_eq!(s.run_state(), RunState::Stopped);
    }

    #[test]
    fn input_pauses_only_while_acting() {
        let s = switch();
        s.on_user_input(ev(UserInputKind::Pointer, Instant::now()));
        assert_eq!(s.run_state(), RunState::Running);
        s.set_acting(true);
        s.on_user_input(ev(UserInputKind::OtherKey, Instant::now()));
        assert_eq!(s.run_state(), RunState::Paused);
        s.resume();
        assert_eq!(s.run_state(), RunState::Running);
    }

    #[test]
    fn resume_cannot_undo_stop_but_new_task_can() {
        let s = switch();
        s.stop();
        s.resume();
        assert_eq!(s.run_state(), RunState::Stopped);
        s.start_task();
        assert_eq!(s.run_state(), RunState::Running);
        assert!(!s.token().is_stopped());
    }

    #[test]
    fn installs_on_platform_monitor() {
        let p = FakePlatform::new();
        let s = switch();
        s.install(&p).unwrap();
        s.set_acting(true);
        p.simulate_user_input(UserInputKind::Pointer);
        assert_eq!(s.run_state(), RunState::Paused);
        p.simulate_user_input(UserInputKind::Escape);
        p.simulate_user_input(UserInputKind::Escape);
        assert_eq!(s.run_state(), RunState::Stopped);
    }

    #[test]
    fn stop_phrases() {
        for yes in [
            "Juvo, stop",
            "stop",
            "Stop!",
            "hey juvo stop now",
            "juvo cancel",
            "रुको",
            "जुवो रुको",
            "बंद करो",
            "Juvo stop it",
        ] {
            assert!(is_stop_phrase(yes), "{yes:?}");
        }
        for no in [
            "stop the music in Spotify",
            "open the stop watch app",
            "juvo",
            "cancel my 3pm meeting",
            "",
        ] {
            assert!(!is_stop_phrase(no), "{no:?}");
        }
    }
}
