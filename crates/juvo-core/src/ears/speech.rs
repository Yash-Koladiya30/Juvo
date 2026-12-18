//! Speech-to-text: the interface local recognisers implement (`juvo-speech`)
//! and the worker that turns what push-to-talk hears into text, with
//! partial results while the user is still speaking.
//!
//! Transcripts are what the user said: they are shown in the bar and handed
//! to the brain, and never logged.

use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use super::audio::Utterance;
use crate::settings::SpeechLanguage;

#[derive(Clone, PartialEq, Eq, Default)]
pub struct Transcript {
    /// Empty when no speech was heard.
    pub text: String,
    /// The language the recogniser heard, when it is one Juvo supports.
    pub language: Option<SpeechLanguage>,
}

impl std::fmt::Debug for Transcript {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print what was said.
        write!(
            f,
            "Transcript({} chars, {:?})",
            self.text.chars().count(),
            self.language
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SttError {
    #[error("the speech model is not installed")]
    NotInstalled,
    #[error("speech recognition failed: {0}")]
    Backend(String),
}

/// A local speech recogniser. Audio is 16 kHz mono and stays in memory.
pub trait SpeechToText: Send + Sync {
    fn name(&self) -> &str;
    /// `languages` are the ones the user speaks (never empty in practice);
    /// the recogniser picks among them.
    fn transcribe(
        &self,
        audio: &Utterance,
        languages: &[SpeechLanguage],
    ) -> Result<Transcript, SttError>;
}

/// A model that loses its place repeats itself ("the the the the…"). Runs
/// of the same word, or the same few words, four or more times long are cut
/// to one.
fn collapse_loops(words: Vec<&str>) -> Vec<&str> {
    const LOOP: usize = 4;
    let mut out: Vec<&str> = Vec::with_capacity(words.len());
    let mut i = 0;
    while i < words.len() {
        let mut skipped = false;
        for unit in 1..=6 {
            let mut repeats = 1;
            while i + (repeats + 1) * unit <= words.len()
                && words[i..i + unit] == words[i + repeats * unit..i + (repeats + 1) * unit]
            {
                repeats += 1;
            }
            if repeats >= LOOP {
                out.extend_from_slice(&words[i..i + unit]);
                i += repeats * unit;
                skipped = true;
                break;
            }
        }
        if !skipped {
            out.push(words[i]);
            i += 1;
        }
    }
    out
}

/// Tidies recogniser output: drops sound tags such as `[BLANK_AUDIO]` or
/// `(music)`, joins lines and spaces, removes runaway repeats, and returns
/// nothing when no words are left.
pub fn clean_transcript(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut depth = 0u32;
    for c in raw.chars() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = depth.saturating_sub(1),
            '♪' | '♫' => {}
            c if depth == 0 => out.push(if c.is_control() { ' ' } else { c }),
            _ => {}
        }
    }
    let joined = collapse_loops(out.split_whitespace().collect()).join(" ");
    if joined.chars().any(char::is_alphanumeric) {
        joined
    } else {
        String::new()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DictationEvent {
    /// What Juvo has made out so far; replaces the previous partial.
    Partial(String),
    /// The finished request.
    Final(Transcript),
    /// The user held the key but said nothing.
    NoSpeech,
    Failed(SttError),
}

enum Job {
    SoFar(Utterance),
    Finish(Utterance),
    Cancel,
    Quit,
}

/// Turns audio into text on its own thread, so listening never waits for
/// the recogniser. Feed it from push-to-talk's events.
pub struct Dictation {
    tx: Sender<Job>,
    thread: Option<JoinHandle<()>>,
}

impl Dictation {
    /// `on_event` runs on the dictation thread, in order.
    pub fn start(
        stt: Arc<dyn SpeechToText>,
        languages: Vec<SpeechLanguage>,
        on_event: impl Fn(DictationEvent) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("juvo-dictation".into())
            .spawn(move || work(&rx, stt.as_ref(), &languages, &on_event))?;
        Ok(Self {
            tx,
            thread: Some(thread),
        })
    }

    /// What has been said so far, while the key is still held. Skipped when
    /// the recogniser is busy or newer audio is already waiting.
    pub fn so_far(&self, audio: Utterance) {
        let _ = self.tx.send(Job::SoFar(audio));
    }

    /// The key was released: this is the whole request.
    pub fn finish(&self, audio: Utterance) {
        let _ = self.tx.send(Job::Finish(audio));
    }

    /// Listening was cancelled: results still on their way are dropped.
    pub fn cancel(&self) {
        let _ = self.tx.send(Job::Cancel);
    }
}

impl Drop for Dictation {
    fn drop(&mut self) {
        let _ = self.tx.send(Job::Quit);
        if let Some(t) = self.thread.take() {
            if t.thread().id() != std::thread::current().id() {
                let _ = t.join();
            }
        }
    }
}

fn work(
    rx: &Receiver<Job>,
    stt: &dyn SpeechToText,
    languages: &[SpeechLanguage],
    on_event: &dyn Fn(DictationEvent),
) {
    let mut waiting: VecDeque<Job> = VecDeque::new();
    let mut last_partial = String::new();
    loop {
        if waiting.is_empty() {
            match rx.recv() {
                Ok(job) => waiting.push_back(job),
                Err(_) => return,
            }
        }
        waiting.extend(rx.try_iter());
        let Some(job) = waiting.pop_front() else {
            continue;
        };
        match job {
            Job::Quit => return,
            Job::Cancel => last_partial.clear(),
            // Anything newer makes this snapshot out of date.
            Job::SoFar(_) if !waiting.is_empty() => {}
            Job::SoFar(audio) => {
                let Ok(t) = stt.transcribe(&audio, languages) else {
                    continue;
                };
                waiting.extend(rx.try_iter());
                // A release or cancel that arrived meanwhile wins.
                if waiting.is_empty() && !t.text.is_empty() && t.text != last_partial {
                    last_partial.clone_from(&t.text);
                    on_event(DictationEvent::Partial(t.text));
                }
            }
            Job::Finish(audio) => {
                last_partial.clear();
                on_event(match stt.transcribe(&audio, languages) {
                    Ok(t) if t.text.is_empty() => DictationEvent::NoSpeech,
                    Ok(t) => DictationEvent::Final(t),
                    Err(e) => DictationEvent::Failed(e),
                });
            }
        }
    }
}

/// Test recogniser: answers with scripted texts in order and records how
/// much audio each call got (never the audio itself).
#[derive(Default)]
pub struct ScriptedStt {
    answers: Mutex<VecDeque<Result<String, SttError>>>,
    pub calls: Mutex<Vec<(usize, Vec<SpeechLanguage>)>>,
    delay: std::time::Duration,
}

impl ScriptedStt {
    pub fn new(answers: impl IntoIterator<Item = Result<&'static str, SttError>>) -> Self {
        Self {
            answers: Mutex::new(answers.into_iter().map(|a| a.map(str::to_owned)).collect()),
            ..Self::default()
        }
    }

    /// Makes every call take this long, like a real model.
    pub fn slow(mut self, delay: std::time::Duration) -> Self {
        self.delay = delay;
        self
    }
}

impl SpeechToText for ScriptedStt {
    fn name(&self) -> &str {
        "scripted"
    }

    fn transcribe(
        &self,
        audio: &Utterance,
        languages: &[SpeechLanguage],
    ) -> Result<Transcript, SttError> {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((audio.samples().len(), languages.to_vec()));
        std::thread::sleep(self.delay);
        let next = self
            .answers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_front();
        let text = next.unwrap_or_else(|| Err(SttError::Backend("script exhausted".into())))?;
        Ok(Transcript {
            text: clean_transcript(&text),
            language: languages.first().copied(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn audio(seconds: usize) -> Utterance {
        Utterance::new(vec![0.1; seconds * 16_000])
    }

    fn rig(stt: ScriptedStt) -> (Dictation, Receiver<DictationEvent>, Arc<ScriptedStt>) {
        let stt = Arc::new(stt);
        let (tx, rx) = mpsc::channel();
        let d = Dictation::start(
            stt.clone(),
            vec![SpeechLanguage::English, SpeechLanguage::Hindi],
            move |e| {
                let _ = tx.send(e);
            },
        )
        .unwrap();
        (d, rx, stt)
    }

    fn next(rx: &Receiver<DictationEvent>) -> DictationEvent {
        rx.recv_timeout(Duration::from_secs(5)).expect("an event")
    }

    #[test]
    fn cleaning() {
        assert_eq!(clean_transcript("  Open   Spotify.\n"), "Open Spotify.");
        assert_eq!(clean_transcript("[BLANK_AUDIO]"), "");
        assert_eq!(clean_transcript("(music) ♪ ♪"), "");
        assert_eq!(
            clean_transcript("scroll down [noise] a bit"),
            "scroll down a bit"
        );
        assert_eq!(clean_transcript("स्क्रीनशॉट लो"), "स्क्रीनशॉट लो");
        assert_eq!(clean_transcript(" ... "), "");
    }

    #[test]
    fn runaway_repeats_are_cut() {
        assert_eq!(
            clean_transcript("scroll down down down down down down"),
            "scroll down"
        );
        assert_eq!(clean_transcript("अप अप अप अप अप अप अप"), "अप");
        assert_eq!(
            clean_transcript("open it open it open it open it now"),
            "open it now"
        );
        // Ordinary repetition is what the user said.
        assert_eq!(clean_transcript("no no no"), "no no no");
        assert_eq!(clean_transcript("very very good"), "very very good");
    }

    #[test]
    fn partials_then_final() {
        let (d, rx, stt) = rig(ScriptedStt::new([
            Ok("open"),
            Ok("open spot"),
            Ok("Open Spotify."),
        ]));
        d.so_far(audio(1));
        assert_eq!(next(&rx), DictationEvent::Partial("open".into()));
        d.so_far(audio(2));
        assert_eq!(next(&rx), DictationEvent::Partial("open spot".into()));
        d.finish(audio(3));
        let DictationEvent::Final(t) = next(&rx) else {
            panic!()
        };
        assert_eq!(t.text, "Open Spotify.");
        let calls = stt.calls.lock().unwrap();
        assert_eq!(
            calls.iter().map(|c| c.0).collect::<Vec<_>>(),
            vec![16_000, 32_000, 48_000]
        );
        assert_eq!(
            calls[0].1,
            vec![SpeechLanguage::English, SpeechLanguage::Hindi]
        );
    }

    #[test]
    fn a_release_beats_partials_still_being_worked_out() {
        let stt =
            ScriptedStt::new([Ok("op"), Ok("Open Spotify.")]).slow(Duration::from_millis(300));
        let (d, rx, stt) = rig(stt);
        d.so_far(audio(1));
        // Wait until the first snapshot is being recognised, however slow
        // the machine; these then arrive while it is still busy.
        for _ in 0..500 {
            if !stt.calls.lock().unwrap().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        d.so_far(audio(2));
        d.so_far(audio(3));
        d.finish(audio(4));
        assert!(matches!(next(&rx), DictationEvent::Final(t) if t.text == "Open Spotify."));
        assert!(
            rx.recv_timeout(Duration::from_millis(150)).is_err(),
            "no stale partial afterwards"
        );
        assert_eq!(
            stt.calls.lock().unwrap().len(),
            2,
            "out-of-date snapshots are skipped"
        );
    }

    #[test]
    fn silence_errors_and_repeats() {
        let (d, rx, _) = rig(ScriptedStt::new([
            Ok("[BLANK_AUDIO]"),
            Err(SttError::NotInstalled),
            Ok("same"),
            Ok("same"),
            Ok("done"),
        ]));
        d.finish(audio(1));
        assert_eq!(next(&rx), DictationEvent::NoSpeech);
        d.finish(audio(1));
        assert_eq!(next(&rx), DictationEvent::Failed(SttError::NotInstalled));
        d.so_far(audio(1));
        assert_eq!(next(&rx), DictationEvent::Partial("same".into()));
        d.so_far(audio(2));
        d.finish(audio(3));
        // The unchanged partial is not sent twice (or was skipped as stale).
        assert!(matches!(next(&rx), DictationEvent::Final(_)));
    }

    #[test]
    fn transcripts_do_not_print_their_text() {
        let t = Transcript {
            text: "my password is hunter2".into(),
            language: Some(SpeechLanguage::English),
        };
        let shown = format!("{t:?} {:?}", DictationEvent::Final(t.clone()));
        assert!(!shown.contains("hunter2"), "{shown}");
    }
}
