//! The wake word state machine. It has no clock and no thread: time is
//! counted in samples, so every rule here is tested without waiting.

use std::collections::VecDeque;

use super::WakeWord;
use crate::ears::{Utterance, SAMPLE_RATE};

/// Audio is judged in pieces of this many samples (20 ms).
const FRAME: usize = SAMPLE_RATE as usize / 50;
const fn frames(ms: u32) -> usize {
    (ms / 20) as usize
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WakeTiming {
    /// Kept from just before the wake phrase was recognised, because the
    /// request often starts in the same breath.
    pub pre_roll_ms: u32,
    /// Give up when nothing is said this long after the wake phrase.
    pub no_speech_ms: u32,
    /// The request ends after this much quiet.
    pub end_silence_ms: u32,
    /// The longest request.
    pub max_ms: u32,
}

impl Default for WakeTiming {
    fn default() -> Self {
        Self {
            pre_roll_ms: 240,
            no_speech_ms: 5_000,
            end_silence_ms: 900,
            max_ms: 30_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum WakeEvent {
    /// The wake phrase was heard; Juvo is listening for the request.
    Woke,
    /// How loud it is now, 0.0..=1.0, about 20 times a second.
    Level(f32),
    /// Everything said so far, about once a second.
    SoFar(Utterance),
    /// The speaker stopped. This is the request.
    Heard(Utterance),
    /// Nothing followed the wake phrase.
    Cancelled,
}

enum State {
    Waiting,
    Request {
        heard: Utterance,
        frames_total: usize,
        speech_frames: usize,
        quiet_run: usize,
        so_far_sent: usize,
        level_frames: Vec<f32>,
    },
}

fn db(frame: &[f32]) -> f32 {
    let mean = frame.iter().map(|s| s * s).sum::<f32>() / frame.len().max(1) as f32;
    10.0 * mean.max(1e-10).log10()
}

/// Waits for the wake phrase, then gathers the request.
pub struct WakeSession {
    detector: Box<dyn WakeWord>,
    timing: WakeTiming,
    state: State,
    pending: Vec<f32>,
    /// The room's quiet level in dB, followed slowly.
    floor_db: f32,
    /// The last moments of audio while waiting (for the pre-roll and for
    /// handing the start of a word to the detector).
    recent: VecDeque<f32>,
    /// Frames left before the detector is rested again.
    awake_frames: usize,
}

impl WakeSession {
    pub fn new(detector: Box<dyn WakeWord>, timing: WakeTiming) -> Self {
        Self {
            detector,
            timing,
            state: State::Waiting,
            pending: Vec::new(),
            floor_db: -50.0,
            recent: VecDeque::new(),
            awake_frames: 0,
        }
    }

    pub fn is_listening(&self) -> bool {
        matches!(self.state, State::Request { .. })
    }

    /// Starts gathering a request at once, as if the wake phrase had just
    /// been heard (Right Option pressed twice). Nothing from before is kept.
    pub fn listen_now(&mut self) -> Vec<WakeEvent> {
        if self.is_listening() {
            return Vec::new();
        }
        self.state = State::Request {
            heard: Utterance::default(),
            frames_total: 0,
            speech_frames: 0,
            quiet_run: 0,
            so_far_sent: 0,
            level_frames: Vec::new(),
        };
        self.recent.clear();
        vec![WakeEvent::Woke]
    }

    /// Stops gathering a request and goes back to waiting (Esc, Stop).
    pub fn cancel(&mut self) {
        self.back_to_waiting();
    }

    fn back_to_waiting(&mut self) {
        self.state = State::Waiting;
        self.recent.clear();
        self.awake_frames = 0;
        self.detector.reset();
    }

    /// Feeds microphone audio and returns what happened, in order.
    pub fn feed(&mut self, samples: &[f32]) -> Vec<WakeEvent> {
        self.pending.extend_from_slice(samples);
        let mut events = Vec::new();
        let mut at = 0;
        while self.pending.len() - at >= FRAME {
            let frame: Vec<f32> = self.pending[at..at + FRAME].to_vec();
            at += FRAME;
            self.frame(&frame, &mut events);
        }
        self.pending.drain(..at);
        events
    }

    fn is_loud(&self, level_db: f32) -> bool {
        level_db > (self.floor_db + 9.0).max(-48.0)
    }

    fn frame(&mut self, frame: &[f32], events: &mut Vec<WakeEvent>) {
        let level_db = db(frame);
        let loud = self.is_loud(level_db);
        match &mut self.state {
            State::Waiting => {
                // Follow the room: quickly when it is quiet, very slowly when
                // it is not, so a steady fan becomes the new quiet within a
                // minute while speech, which comes and goes, barely moves it.
                let pull = if loud { 0.002 } else { 0.05 };
                self.floor_db += pull * (level_db.clamp(-70.0, -30.0) - self.floor_db);
                let keep = FRAME * frames(self.timing.pre_roll_ms.max(300));
                self.recent.extend(frame);
                while self.recent.len() > keep {
                    self.recent.pop_front();
                }
                // The detector only runs around sound, so a quiet room costs
                // almost nothing. It rests after 1.5 s of quiet.
                let was_awake = self.awake_frames > 0;
                if loud {
                    self.awake_frames = frames(1_500);
                } else {
                    self.awake_frames = self.awake_frames.saturating_sub(1);
                }
                if self.awake_frames == 0 {
                    if was_awake {
                        self.detector.reset();
                    }
                    return;
                }
                let woke = if was_awake {
                    self.detector.heard(frame)
                } else {
                    // Waking up: include the moment before, so the first
                    // sound of the phrase is not lost.
                    let lead: Vec<f32> = self.recent.iter().copied().collect();
                    self.detector.heard(&lead)
                };
                if woke {
                    let take = (FRAME * frames(self.timing.pre_roll_ms)).min(self.recent.len());
                    let pre: Vec<f32> = self
                        .recent
                        .iter()
                        .skip(self.recent.len() - take)
                        .copied()
                        .collect();
                    self.state = State::Request {
                        heard: Utterance::new(pre),
                        frames_total: 0,
                        speech_frames: 0,
                        quiet_run: 0,
                        so_far_sent: 0,
                        level_frames: Vec::new(),
                    };
                    self.recent.clear();
                    events.push(WakeEvent::Woke);
                }
            }
            State::Request {
                heard,
                frames_total,
                speech_frames,
                quiet_run,
                so_far_sent,
                level_frames,
            } => {
                heard.push(frame);
                *frames_total += 1;
                if loud {
                    *speech_frames += 1;
                    *quiet_run = 0;
                } else {
                    *quiet_run += 1;
                }
                level_frames.extend_from_slice(frame);
                if level_frames.len() >= SAMPLE_RATE as usize / 20 {
                    events.push(WakeEvent::Level(crate::ears::level(level_frames)));
                    level_frames.clear();
                }
                if heard.samples().len() - *so_far_sent >= SAMPLE_RATE as usize {
                    *so_far_sent = heard.samples().len();
                    events.push(WakeEvent::SoFar(heard.clone()));
                }
                // A cough is not a request: speech needs 160 ms of sound.
                let spoke = *speech_frames >= frames(160);
                let done = if spoke {
                    *quiet_run >= frames(self.timing.end_silence_ms)
                        || *frames_total >= frames(self.timing.max_ms)
                } else {
                    *frames_total >= frames(self.timing.no_speech_ms)
                };
                if done {
                    let mut request = std::mem::take(heard);
                    self.back_to_waiting();
                    if spoke {
                        // Drop the quiet at the end, but for a short tail.
                        let quiet =
                            FRAME * frames(self.timing.end_silence_ms).saturating_sub(frames(200));
                        let keep = request.samples().len().saturating_sub(quiet);
                        request = Utterance::new(request.samples()[..keep].to_vec());
                        events.push(WakeEvent::Heard(request));
                    } else {
                        events.push(WakeEvent::Cancelled);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
