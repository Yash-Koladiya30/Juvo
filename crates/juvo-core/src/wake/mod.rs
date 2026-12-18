//! "Hey Juvo": waiting for the wake phrase, then recording the request
//! until the speaker stops.
//!
//! While waiting, audio is only ever shown to the wake word detector and
//! then dropped; nothing is kept, transcribed or logged. Only what is said
//! after the wake phrase becomes a request.

mod listener;
mod session;

pub use listener::WakeListener;
pub use session::{WakeEvent, WakeSession, WakeTiming};

/// Hears one phrase in a stream of 16 kHz mono audio (`juvo-speech` has
/// the real one).
pub trait WakeWord: Send {
    /// True when the wake phrase was just heard.
    fn heard(&mut self, samples: &[f32]) -> bool;
    /// Forgets the audio so far.
    fn reset(&mut self);
}

/// Removes the wake phrase, or the tail of it, from the start of a
/// transcript ("Hey Juvo, open Notes" → "open Notes"). Recording starts a
/// moment before the phrase ends, so part of it can be heard again.
pub fn strip_wake_phrase(text: &str) -> &str {
    const NAMES: &[&str] = &["juvo", "jubo", "juvo's", "जुवो", "vo"];
    let mut rest = text.trim_start();
    for _ in 0..2 {
        let end = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '\''))
            .unwrap_or(rest.len());
        let word = rest[..end].to_lowercase();
        let is_greeting = matches!(word.as_str(), "hey" | "hi" | "ok" | "okay" | "हे");
        if !(is_greeting || NAMES.contains(&word.as_str())) {
            break;
        }
        let after =
            rest[end..].trim_start_matches(|c: char| c.is_whitespace() || ",.!?…-".contains(c));
        // A greeting only counts when the name follows it.
        if is_greeting {
            let next_end = after
                .find(|c: char| !(c.is_alphanumeric() || c == '\''))
                .unwrap_or(after.len());
            if !NAMES.contains(&after[..next_end].to_lowercase().as_str()) {
                break;
            }
        }
        rest = after;
        if !is_greeting {
            break;
        }
    }
    rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wake_phrase_is_stripped_from_the_request() {
        assert_eq!(strip_wake_phrase("Hey Juvo, open Notes"), "open Notes");
        assert_eq!(strip_wake_phrase("Juvo. Scroll down"), "Scroll down");
        assert_eq!(
            strip_wake_phrase("vo, open the calculator."),
            "open the calculator."
        );
        assert_eq!(strip_wake_phrase("  हे जुवो स्क्रीनशॉट लो"), "स्क्रीनशॉट लो");
        assert_eq!(strip_wake_phrase("Hey Juvo"), "");
    }

    #[test]
    fn ordinary_requests_are_left_alone() {
        assert_eq!(strip_wake_phrase("Hey, open Notes"), "Hey, open Notes");
        assert_eq!(
            strip_wake_phrase("Open Juvo settings"),
            "Open Juvo settings"
        );
        assert_eq!(
            strip_wake_phrase("Okay then scroll down"),
            "Okay then scroll down"
        );
        assert_eq!(
            strip_wake_phrase("vote for the best one"),
            "vote for the best one"
        );
        assert_eq!(strip_wake_phrase(""), "");
    }
}
