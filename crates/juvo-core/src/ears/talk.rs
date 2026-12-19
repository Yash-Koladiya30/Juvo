//! Push-to-talk: joins the hotkey, the tap-or-hold decision and the
//! microphone, and reports what happened.

use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

use super::audio::{level, Utterance, SAMPLE_RATE};
use super::hold::{Hold, HoldTiming, Step};
use crate::platform::{
    HotkeyListener, HotkeyState, MicEvent, MicSession, Microphone, Permission, PermissionStatus,
    Permissions, PlatformError,
};

#[derive(Debug, Clone, PartialEq)]
pub enum TalkEvent {
    /// A short press: open the bar for typing.
    Tapped,
    /// The user is holding the key and Juvo is listening.
    Listening,
    /// How loud it is now, 0.0..=1.0, about 20 times a second.
    Level(f32),
    /// Everything said so far, about once a second while the key is held,
    /// for partial transcripts.
    SoFar(Utterance),
    /// The user let go. This is everything they said.
    Heard(Utterance),
    Cancelled,
    /// Juvo could not listen. `PermissionDenied` also means the OS was asked
    /// to show its microphone prompt, if it still can.
    Failed(PlatformError),
}

enum Msg {
    Key(HotkeyState, Instant),
    /// Fn: talks when held; a short press does nothing.
    HoldOnly(HotkeyState, Instant),
    /// Fn turned out to be part of a shortcut.
    AbortHoldOnly,
    Mic(u64, MicEvent),
    Cancel,
    Quit,
}

/// Runs push-to-talk on its own thread until dropped.
pub struct PushToTalk {
    tx: Sender<Msg>,
    thread: Option<JoinHandle<()>>,
}

impl PushToTalk {
    /// `on_event` runs on the push-to-talk thread, in order.
    pub fn start(
        mic: Arc<dyn Microphone>,
        permissions: Arc<dyn Permissions>,
        timing: HoldTiming,
        on_event: impl Fn(TalkEvent) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let mut worker = Worker {
            hold: Hold::new(timing),
            mic,
            permissions,
            tx: tx.clone(),
            on_event: Box::new(on_event),
            session: None,
            session_id: 0,
            heard: Utterance::default(),
            since_level: Vec::new(),
            so_far_sent: 0,
            listening: false,
            problem: None,
            hold_only: false,
        };
        let thread = std::thread::Builder::new()
            .name("juvo-push-to-talk".into())
            .spawn(move || loop {
                let msg = match worker.hold.deadline() {
                    // A waiting message always comes before the deadline.
                    Some(d) => rx.recv_timeout(d.saturating_duration_since(Instant::now())),
                    None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };
                match msg {
                    Ok(Msg::Quit) | Err(RecvTimeoutError::Disconnected) => return,
                    Ok(msg) => worker.handle(msg),
                    Err(RecvTimeoutError::Timeout) => {}
                }
                let step = worker.hold.tick(Instant::now());
                worker.act(step);
            })?;
        Ok(Self {
            tx,
            thread: Some(thread),
        })
    }

    /// Give this to [`crate::platform::GlobalHotkey::set_hotkey`].
    pub fn listener(&self) -> HotkeyListener {
        let tx = self.tx.clone();
        Box::new(move |e| {
            let _ = tx.send(Msg::Key(e.state, e.at));
        })
    }

    /// Stops listening and throws away what was said (Esc, Stop).
    pub fn cancel(&self) {
        let _ = self.tx.send(Msg::Cancel);
    }

    /// For a key that talks only while held (Fn): its press and release.
    /// A short press does nothing, since the system has its own use for it.
    pub fn hold_only(&self) -> HoldOnlyKey {
        HoldOnlyKey(self.tx.clone())
    }
}

/// See [`PushToTalk::hold_only`].
#[derive(Clone)]
pub struct HoldOnlyKey(Sender<Msg>);

impl HoldOnlyKey {
    pub fn key(&self, state: HotkeyState, at: Instant) {
        let _ = self.0.send(Msg::HoldOnly(state, at));
    }

    /// The key was part of a shortcut after all: forget this press quietly
    /// (or, if Juvo was already listening, stop as if cancelled).
    pub fn abort(&self) {
        let _ = self.0.send(Msg::AbortHoldOnly);
    }
}

impl Drop for PushToTalk {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Quit);
        if let Some(t) = self.thread.take() {
            // Dropped from inside `on_event`: it ends right after.
            if t.thread().id() != std::thread::current().id() {
                let _ = t.join();
            }
        }
    }
}

struct Worker {
    hold: Hold,
    mic: Arc<dyn Microphone>,
    permissions: Arc<dyn Permissions>,
    tx: Sender<Msg>,
    on_event: Box<dyn Fn(TalkEvent) + Send>,
    session: Option<MicSession>,
    /// Tells late audio of an earlier recording from the current one.
    session_id: u64,
    heard: Utterance,
    since_level: Vec<f32>,
    /// Samples in `heard` when the last `SoFar` went out.
    so_far_sent: usize,
    listening: bool,
    /// Why there is no microphone. Only reported for a hold: a tap opens the
    /// bar for typing, which needs none.
    problem: Option<PlatformError>,
    /// The key now down is one that only talks when held (Fn).
    hold_only: bool,
}

impl Worker {
    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Key(HotkeyState::Pressed, at) => {
                self.hold_only = false;
                let step = self.hold.pressed(at);
                self.act(step);
            }
            Msg::HoldOnly(HotkeyState::Pressed, at) => {
                // Never takes over from the talk key already held.
                if self.hold.deadline().is_none() && !self.listening {
                    self.hold_only = true;
                    let step = self.hold.pressed(at);
                    self.act(step);
                }
            }
            Msg::HoldOnly(HotkeyState::Released, at) if self.hold_only => {
                let step = self.hold.released(at);
                self.act(step);
            }
            Msg::HoldOnly(HotkeyState::Released, _) => {}
            Msg::AbortHoldOnly if self.hold_only => {
                self.hold_only = false;
                let step = self.hold.cancel();
                if self.listening {
                    self.act(step);
                } else {
                    self.discard();
                }
            }
            Msg::AbortHoldOnly => {}
            Msg::Key(HotkeyState::Released, at) => {
                let step = self.hold.released(at);
                self.act(step);
            }
            Msg::Cancel => {
                let step = self.hold.cancel();
                self.act(step);
            }
            Msg::Mic(id, event) if id == self.session_id && self.session.is_some() => match event {
                MicEvent::Samples(s) => self.add(&s),
                MicEvent::Lost(e) => {
                    self.session = None;
                    self.problem = Some(e);
                    if self.listening {
                        self.fail();
                    }
                }
            },
            Msg::Mic(..) | Msg::Quit => {}
        }
    }

    fn act(&mut self, step: Step) {
        match step {
            Step::Nothing => {}
            Step::Record => self.record(),
            Step::Listening if self.problem.is_some() => self.fail(),
            Step::Listening => {
                self.listening = true;
                self.emit(TalkEvent::Listening);
            }
            Step::Tapped if self.hold_only => {
                self.hold_only = false;
                self.discard();
            }
            Step::Tapped => {
                self.discard();
                self.emit(TalkEvent::Tapped);
            }
            Step::Cancelled => {
                self.discard();
                self.emit(TalkEvent::Cancelled);
            }
            Step::Finished if self.problem.is_some() => self.fail(),
            Step::Finished => {
                let heard = self.discard();
                self.emit(if heard.is_empty() {
                    TalkEvent::Failed(PlatformError::NotFound("sound from the microphone".into()))
                } else {
                    TalkEvent::Heard(heard)
                });
            }
        }
    }

    fn record(&mut self) {
        self.discard();
        self.session_id += 1;
        self.problem = self.open().err();
    }

    fn open(&mut self) -> Result<(), PlatformError> {
        let status = self.permissions.permission_status(Permission::Microphone)?;
        if !status.is_usable() {
            // Without permission macOS delivers silence, not an error.
            return Err(PlatformError::PermissionDenied(Permission::Microphone));
        }
        let (tx, id) = (self.tx.clone(), self.session_id);
        self.session = Some(self.mic.open_microphone(Box::new(move |e| {
            let _ = tx.send(Msg::Mic(id, e));
        }))?);
        Ok(())
    }

    fn add(&mut self, samples: &[f32]) {
        const LEVEL_EVERY: usize = SAMPLE_RATE as usize / 20;
        self.heard.push(samples);
        if !self.listening {
            return;
        }
        self.since_level.extend_from_slice(samples);
        if self.since_level.len() >= LEVEL_EVERY {
            let l = level(&self.since_level);
            self.since_level.clear();
            self.emit(TalkEvent::Level(l));
        }
        if self.heard.samples().len() - self.so_far_sent >= SAMPLE_RATE as usize {
            self.so_far_sent = self.heard.samples().len();
            self.emit(TalkEvent::SoFar(self.heard.clone()));
        }
    }

    fn fail(&mut self) {
        let problem = self.problem.take();
        self.discard();
        self.hold.cancel();
        let Some(problem) = problem else { return };
        if problem == PlatformError::PermissionDenied(Permission::Microphone)
            && self.permissions.permission_status(Permission::Microphone)
                == Ok(PermissionStatus::NotDetermined)
        {
            // The user tried to talk, so now is the moment to ask.
            let _ = self.permissions.request_permission(Permission::Microphone);
        }
        self.emit(TalkEvent::Failed(problem));
    }

    /// Closes the microphone and hands back what was recorded.
    fn discard(&mut self) -> Utterance {
        self.session = None;
        self.listening = false;
        self.problem = None;
        self.since_level.clear();
        self.so_far_sent = 0;
        std::mem::take(&mut self.heard)
    }

    fn emit(&self, e: TalkEvent) {
        (self.on_event)(e);
    }
}

#[cfg(test)]
mod tests;
