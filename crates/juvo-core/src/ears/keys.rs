//! Talking without the talk key: holding Fn (macOS) talks like holding the
//! talk key, and pressing Right Option (Right Alt on Windows) twice quickly
//! listens for one request, hands-free, until the user stops speaking.
//!
//! The operating system only reports these two keys going down and up, and
//! that some other key was pressed: never which one. Pure logic on event
//! times, so it needs no clock and tests are exact.

use std::time::{Duration, Instant};

/// The two keys that start talking on their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TalkKey {
    /// The Fn (Globe) key, alone. macOS only: Windows never sees it.
    Fn,
    /// Right Option on macOS, Right Alt on Windows.
    RightOption,
}

/// What the keyboard did, as far as talking is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TalkKeyEvent {
    Down(TalkKey),
    Up(TalkKey),
    /// Any other key or modifier: the keys above are part of a shortcut.
    Other,
}

/// What push-to-talk must do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TalkKeyAction {
    /// Fn went down: like pressing the talk key, but a short press does
    /// nothing (macOS has its own use for a tap of Fn).
    Press(Instant),
    /// Fn came up.
    Release(Instant),
    /// Fn turned out to be part of a shortcut (Fn+Delete, Fn+arrow): forget
    /// this press without a word.
    Abort,
    /// Right Option twice: listen for one request now.
    HandsFree,
}

/// Longest press that counts as a tap of Right Option.
pub const TAP_MAX: Duration = Duration::from_millis(300);
/// Longest wait between the two taps.
pub const DOUBLE_TAP_GAP: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Right {
    Idle,
    Down {
        since: Instant,
        second: bool,
    },
    /// One clean tap ended at `at`.
    Tapped {
        at: Instant,
    },
}

/// Turns key events into talking. See the module docs.
#[derive(Debug)]
pub struct TalkKeys {
    /// Fn is down alone and pressed the talk key.
    fn_talking: bool,
    right: Right,
}

impl Default for TalkKeys {
    fn default() -> Self {
        Self::new()
    }
}

impl TalkKeys {
    pub fn new() -> Self {
        Self {
            fn_talking: false,
            right: Right::Idle,
        }
    }

    pub fn feed(&mut self, event: TalkKeyEvent, at: Instant) -> Option<TalkKeyAction> {
        match event {
            TalkKeyEvent::Down(TalkKey::Fn) => {
                self.right = Right::Idle;
                if self.fn_talking {
                    return None;
                }
                self.fn_talking = true;
                Some(TalkKeyAction::Press(at))
            }
            TalkKeyEvent::Up(TalkKey::Fn) => {
                if !self.fn_talking {
                    return None;
                }
                self.fn_talking = false;
                Some(TalkKeyAction::Release(at))
            }
            // Key repeat while held: the press started earlier.
            TalkKeyEvent::Down(TalkKey::RightOption)
                if matches!(self.right, Right::Down { .. }) =>
            {
                None
            }
            TalkKeyEvent::Down(TalkKey::RightOption) => {
                let action = self.abort_fn();
                let second = matches!(self.right, Right::Tapped { at: end }
                    if at.saturating_duration_since(end) <= DOUBLE_TAP_GAP);
                self.right = Right::Down { since: at, second };
                action
            }
            TalkKeyEvent::Up(TalkKey::RightOption) => match self.right {
                Right::Down { since, second } if at.saturating_duration_since(since) <= TAP_MAX => {
                    if second {
                        self.right = Right::Idle;
                        Some(TalkKeyAction::HandsFree)
                    } else {
                        self.right = Right::Tapped { at };
                        None
                    }
                }
                _ => {
                    self.right = Right::Idle;
                    None
                }
            },
            TalkKeyEvent::Other => {
                self.right = Right::Idle;
                self.abort_fn()
            }
        }
    }

    fn abort_fn(&mut self) -> Option<TalkKeyAction> {
        if self.fn_talking {
            self.fn_talking = false;
            Some(TalkKeyAction::Abort)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TalkKey::{Fn, RightOption};
    use TalkKeyEvent::{Down, Other, Up};

    fn ms(t0: Instant, n: u64) -> Instant {
        t0 + Duration::from_millis(n)
    }

    #[test]
    fn holding_fn_talks_and_letting_go_ends_it() {
        let (mut k, t0) = (TalkKeys::new(), Instant::now());
        assert_eq!(k.feed(Down(Fn), t0), Some(TalkKeyAction::Press(t0)));
        // Key repeat or a second report changes nothing.
        assert_eq!(k.feed(Down(Fn), ms(t0, 50)), None);
        let up = ms(t0, 900);
        assert_eq!(k.feed(Up(Fn), up), Some(TalkKeyAction::Release(up)));
        assert_eq!(k.feed(Up(Fn), ms(t0, 950)), None);
    }

    #[test]
    fn fn_in_a_shortcut_is_forgotten() {
        let (mut k, t0) = (TalkKeys::new(), Instant::now());
        k.feed(Down(Fn), t0);
        // Fn+Delete: the press is dropped, and letting go says nothing.
        assert_eq!(k.feed(Other, ms(t0, 80)), Some(TalkKeyAction::Abort));
        assert_eq!(k.feed(Up(Fn), ms(t0, 200)), None);
        // Other keys with Fn up do nothing.
        assert_eq!(k.feed(Other, ms(t0, 300)), None);
    }

    #[test]
    fn right_option_twice_listens_hands_free() {
        let (mut k, t0) = (TalkKeys::new(), Instant::now());
        assert_eq!(k.feed(Down(RightOption), t0), None);
        assert_eq!(k.feed(Up(RightOption), ms(t0, 90)), None);
        assert_eq!(k.feed(Down(RightOption), ms(t0, 250)), None);
        assert_eq!(
            k.feed(Up(RightOption), ms(t0, 330)),
            Some(TalkKeyAction::HandsFree)
        );
        // A third tap starts over.
        k.feed(Down(RightOption), ms(t0, 400));
        assert_eq!(k.feed(Up(RightOption), ms(t0, 450)), None);
    }

    #[test]
    fn slow_taps_long_presses_and_typing_are_not_a_double_tap() {
        let (mut k, t0) = (TalkKeys::new(), Instant::now());
        // Too far apart.
        k.feed(Down(RightOption), t0);
        k.feed(Up(RightOption), ms(t0, 80));
        k.feed(Down(RightOption), ms(t0, 600));
        assert_eq!(k.feed(Up(RightOption), ms(t0, 680)), None);

        // Held too long: Option is being used to type.
        let t1 = ms(t0, 5_000);
        k.feed(Down(RightOption), t1);
        k.feed(Up(RightOption), ms(t1, 80));
        k.feed(Down(RightOption), ms(t1, 200));
        assert_eq!(k.feed(Up(RightOption), ms(t1, 700)), None);

        // Option+E in between: a shortcut, not a tap.
        let t2 = ms(t0, 10_000);
        k.feed(Down(RightOption), t2);
        k.feed(Other, ms(t2, 40));
        k.feed(Up(RightOption), ms(t2, 90));
        k.feed(Down(RightOption), ms(t2, 200));
        assert_eq!(k.feed(Up(RightOption), ms(t2, 260)), None);
    }

    #[test]
    fn a_held_right_option_repeating_is_not_a_tap() {
        let (mut k, t0) = (TalkKeys::new(), Instant::now());
        k.feed(Down(RightOption), t0);
        k.feed(Up(RightOption), ms(t0, 80));
        k.feed(Down(RightOption), ms(t0, 200));
        // Windows repeats the key while it is held.
        for n in [500, 530, 560, 590] {
            assert_eq!(k.feed(Down(RightOption), ms(t0, n)), None);
        }
        assert_eq!(k.feed(Up(RightOption), ms(t0, 600)), None);
    }

    #[test]
    fn right_option_while_fn_is_held_drops_the_fn_press() {
        let (mut k, t0) = (TalkKeys::new(), Instant::now());
        k.feed(Down(Fn), t0);
        assert_eq!(
            k.feed(Down(RightOption), ms(t0, 100)),
            Some(TalkKeyAction::Abort)
        );
    }
}
