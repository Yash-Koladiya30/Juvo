//! Tap or hold? A tap of the hotkey opens the bar; holding it talks.
//!
//! Pure logic on event times, so it needs no clock and tests are exact.

use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoldTiming {
    /// Held at least this long means talking; shorter is a tap.
    pub hold_after: Duration,
    /// Keep listening this long after release: people let go on the last word.
    pub tail: Duration,
    /// Stop by itself after this long, in case a release is never reported.
    pub max_talk: Duration,
}

impl Default for HoldTiming {
    fn default() -> Self {
        Self {
            hold_after: Duration::from_millis(250),
            tail: Duration::from_millis(120),
            max_talk: Duration::from_secs(60),
        }
    }
}

/// What the caller must do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Nothing,
    /// The key went down. Start recording at once, since the first word often
    /// comes with the press; it is thrown away if this turns out to be a tap.
    Record,
    /// It is a hold: show that Juvo is listening.
    Listening,
    Tapped,
    Finished,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    Down {
        since: Instant,
    },
    Talking {
        since: Instant,
    },
    Tail {
        since: Instant,
        until: Instant,
    },
    /// Finished or cancelled while the key is still down.
    WaitForRelease,
}

#[derive(Debug)]
pub(super) struct Hold {
    timing: HoldTiming,
    state: State,
}

impl Hold {
    pub fn new(timing: HoldTiming) -> Self {
        Self {
            timing,
            state: State::Idle,
        }
    }

    pub fn pressed(&mut self, at: Instant) -> Step {
        match self.state {
            State::Idle | State::WaitForRelease => {
                self.state = State::Down { since: at };
                Step::Record
            }
            // Pressed again right after letting go: the same sentence goes on.
            State::Tail { since, .. } => {
                self.state = State::Talking { since };
                Step::Nothing
            }
            // Key repeat.
            State::Down { .. } | State::Talking { .. } => Step::Nothing,
        }
    }

    pub fn released(&mut self, at: Instant) -> Step {
        match self.state {
            State::Down { since } | State::Talking { since } => {
                if at.saturating_duration_since(since) < self.timing.hold_after {
                    self.state = State::Idle;
                    Step::Tapped
                } else {
                    self.state = State::Tail {
                        since,
                        until: at + self.timing.tail,
                    };
                    Step::Nothing
                }
            }
            State::WaitForRelease => {
                self.state = State::Idle;
                Step::Nothing
            }
            State::Idle | State::Tail { .. } => Step::Nothing,
        }
    }

    pub fn cancel(&mut self) -> Step {
        self.state = match self.state {
            State::Idle | State::WaitForRelease => return Step::Nothing,
            State::Down { .. } | State::Talking { .. } => State::WaitForRelease,
            State::Tail { .. } => State::Idle,
        };
        Step::Cancelled
    }

    /// Call when [`Self::deadline`] has passed.
    pub fn tick(&mut self, now: Instant) -> Step {
        match (self.state, self.deadline()) {
            (_, Some(d)) if now < d => Step::Nothing,
            (State::Down { since }, _) => {
                self.state = State::Talking { since };
                Step::Listening
            }
            (State::Talking { .. }, _) => {
                self.state = State::WaitForRelease;
                Step::Finished
            }
            (State::Tail { .. }, _) => {
                self.state = State::Idle;
                Step::Finished
            }
            (State::Idle | State::WaitForRelease, _) => Step::Nothing,
        }
    }

    /// When something changes without another key event.
    pub fn deadline(&self) -> Option<Instant> {
        match self.state {
            State::Down { since } => Some(since + self.timing.hold_after),
            State::Talking { since } => Some(since + self.timing.max_talk),
            State::Tail { until, .. } => Some(until),
            State::Idle | State::WaitForRelease => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn hold() -> (Hold, Instant) {
        (Hold::new(HoldTiming::default()), Instant::now())
    }

    #[test]
    fn short_press_is_a_tap() {
        let (mut h, t) = hold();
        assert_eq!(h.pressed(t), Step::Record);
        assert_eq!(h.tick(t + ms(200)), Step::Nothing);
        assert_eq!(h.released(t + ms(249)), Step::Tapped);
        assert_eq!(h.deadline(), None);
    }

    #[test]
    fn long_press_talks_and_keeps_the_last_word() {
        let (mut h, t) = hold();
        h.pressed(t);
        assert_eq!(h.deadline(), Some(t + ms(250)));
        assert_eq!(h.tick(t + ms(250)), Step::Listening);
        assert_eq!(h.released(t + ms(2_000)), Step::Nothing);
        assert_eq!(h.tick(t + ms(2_100)), Step::Nothing);
        assert_eq!(h.tick(t + ms(2_120)), Step::Finished);
        assert_eq!(h.deadline(), None);
    }

    #[test]
    fn the_release_time_decides_not_when_it_is_handled() {
        // Opening a microphone can take longer than the hold time.
        let (mut h, t) = hold();
        h.pressed(t);
        assert_eq!(h.tick(t + ms(400)), Step::Listening);
        assert_eq!(h.released(t + ms(100)), Step::Tapped);

        let (mut h, t) = hold();
        h.pressed(t);
        assert_eq!(h.released(t + ms(900)), Step::Nothing);
        assert_eq!(h.tick(t + ms(1_500)), Step::Finished);
    }

    #[test]
    fn key_repeat_changes_nothing() {
        let (mut h, t) = hold();
        h.pressed(t);
        assert_eq!(h.pressed(t + ms(30)), Step::Nothing);
        h.tick(t + ms(250));
        assert_eq!(h.pressed(t + ms(260)), Step::Nothing);
        assert_eq!(h.released(t + ms(100)), Step::Tapped);
    }

    #[test]
    fn pressing_again_at_once_goes_on_listening() {
        let (mut h, t) = hold();
        h.pressed(t);
        h.tick(t + ms(250));
        h.released(t + ms(1_000));
        assert_eq!(h.pressed(t + ms(1_050)), Step::Nothing);
        assert_eq!(h.tick(t + ms(1_120)), Step::Nothing);
        h.released(t + ms(1_500));
        assert_eq!(h.tick(t + ms(1_620)), Step::Finished);
    }

    #[test]
    fn a_lost_release_cannot_keep_the_microphone_open() {
        let (mut h, t) = hold();
        h.pressed(t);
        h.tick(t + ms(250));
        assert_eq!(h.tick(t + ms(59_999)), Step::Nothing);
        assert_eq!(h.tick(t + ms(60_000)), Step::Finished);
        assert_eq!(h.deadline(), None);
        // The next press works whether or not the release ever arrives.
        assert_eq!(h.pressed(t + ms(70_000)), Step::Record);
    }

    #[test]
    fn cancel_drops_everything_until_the_key_is_up() {
        let (mut h, t) = hold();
        assert_eq!(h.cancel(), Step::Nothing);
        h.pressed(t);
        h.tick(t + ms(250));
        assert_eq!(h.cancel(), Step::Cancelled);
        assert_eq!(h.deadline(), None);
        assert_eq!(h.released(t + ms(900)), Step::Nothing);
        assert_eq!(h.cancel(), Step::Nothing);
        assert_eq!(h.pressed(t + ms(1_000)), Step::Record);
    }
}
