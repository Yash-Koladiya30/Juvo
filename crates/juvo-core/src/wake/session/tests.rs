use super::*;
use std::sync::{Arc, Mutex};

/// A detector that "hears" the phrase once it has been fed `after` loud
/// samples, and records how much audio it was given at all.
#[derive(Default)]
struct Log {
    fed: usize,
    resets: usize,
}

struct FakeWake {
    loud_needed: usize,
    loud_seen: usize,
    log: Arc<Mutex<Log>>,
}

impl WakeWord for FakeWake {
    fn heard(&mut self, samples: &[f32]) -> bool {
        self.log.lock().unwrap().fed += samples.len();
        self.loud_seen += samples.iter().filter(|s| s.abs() > 0.05).count();
        if self.loud_seen >= self.loud_needed {
            self.loud_seen = 0;
            return true;
        }
        false
    }

    fn reset(&mut self) {
        self.loud_seen = 0;
        self.log.lock().unwrap().resets += 1;
    }
}

const SECOND: usize = 16_000;

fn session(loud_needed: usize) -> (WakeSession, Arc<Mutex<Log>>) {
    let log = Arc::new(Mutex::new(Log::default()));
    let wake = FakeWake {
        loud_needed,
        loud_seen: 0,
        log: log.clone(),
    };
    (WakeSession::new(Box::new(wake), WakeTiming::default()), log)
}

fn quiet(samples: usize) -> Vec<f32> {
    // A little room noise, far below speech.
    (0..samples)
        .map(|i| if i % 2 == 0 { 0.001 } else { -0.001 })
        .collect()
}

fn speech(samples: usize) -> Vec<f32> {
    (0..samples)
        .map(|i| if i % 2 == 0 { 0.2 } else { -0.2 })
        .collect()
}

/// Feeds in microphone-sized pieces and returns everything but levels.
fn feed(s: &mut WakeSession, audio: &[f32]) -> Vec<WakeEvent> {
    audio
        .chunks(1_600)
        .flat_map(|c| s.feed(c))
        .filter(|e| !matches!(e, WakeEvent::Level(_)))
        .collect()
}

#[test]
fn a_quiet_room_never_runs_the_detector() {
    let (mut s, log) = session(SECOND / 2);
    assert!(feed(&mut s, &quiet(60 * SECOND)).is_empty());
    assert_eq!(log.lock().unwrap().fed, 0, "silence costs nothing");
    assert!(!s.is_listening());
}

#[test]
fn wake_then_request_then_quiet_ends_it() {
    let (mut s, _) = session(SECOND / 2);
    feed(&mut s, &quiet(2 * SECOND));
    // "Hey Juvo" (0.5 s) and the request in the same breath (1.5 s more).
    let events = feed(&mut s, &speech(2 * SECOND));
    assert_eq!(events[0], WakeEvent::Woke);
    assert!(events.iter().any(|e| matches!(e, WakeEvent::SoFar(_))));
    assert!(s.is_listening());
    let events: Vec<WakeEvent> = feed(&mut s, &quiet(2 * SECOND))
        .into_iter()
        .filter(|e| !matches!(e, WakeEvent::SoFar(_)))
        .collect();
    let [WakeEvent::Heard(request)] = events.as_slice() else {
        panic!("{events:?}")
    };
    // Pre-roll + the 1.5 s after the phrase + a short quiet tail.
    let seconds = request.duration().as_secs_f64();
    assert!((1.7..2.2).contains(&seconds), "{seconds}");
    assert!(!s.is_listening());
}

#[test]
fn nothing_after_the_phrase_is_cancelled() {
    let (mut s, _) = session(SECOND / 2);
    let mut events = feed(&mut s, &speech(SECOND / 2 + 320));
    assert_eq!(events, vec![WakeEvent::Woke]);
    events = feed(&mut s, &quiet(6 * SECOND));
    assert_eq!(
        events
            .iter()
            .filter(|e| !matches!(e, WakeEvent::SoFar(_)))
            .collect::<Vec<_>>(),
        vec![&WakeEvent::Cancelled]
    );
    // And it waits for the phrase again.
    assert_eq!(feed(&mut s, &speech(SECOND))[0], WakeEvent::Woke);
}

#[test]
fn a_request_cannot_run_forever() {
    let (mut s, _) = session(SECOND / 2);
    let events = feed(&mut s, &speech(40 * SECOND));
    let heard: Vec<&Utterance> = events
        .iter()
        .filter_map(|e| {
            if let WakeEvent::Heard(u) = e {
                Some(u)
            } else {
                None
            }
        })
        .collect();
    assert!(!heard.is_empty());
    assert!(heard[0].duration().as_secs() <= 31);
}

#[test]
fn cancel_goes_back_to_waiting_and_drops_the_audio() {
    let (mut s, log) = session(SECOND / 2);
    feed(&mut s, &speech(SECOND));
    assert!(s.is_listening());
    s.cancel();
    assert!(!s.is_listening());
    assert!(log.lock().unwrap().resets >= 1);
    assert!(feed(&mut s, &quiet(3 * SECOND)).is_empty(), "no late Heard");
}

#[test]
fn the_detector_rests_after_sound_stops() {
    let (mut s, log) = session(usize::MAX);
    feed(&mut s, &speech(SECOND));
    feed(&mut s, &quiet(10 * SECOND));
    let fed = log.lock().unwrap().fed;
    // One second of sound plus the 1.5 s it stays awake, and the lead-in.
    assert!(fed < 3 * SECOND, "fed {fed}");
    assert!(log.lock().unwrap().resets >= 1);
}

#[test]
fn a_noisy_room_becomes_the_new_quiet() {
    let (mut s, log) = session(usize::MAX);
    // A steady fan: loud at first, then the floor follows it.
    let fan: Vec<f32> = (0..120 * SECOND)
        .map(|i| if i % 2 == 0 { 0.01 } else { -0.01 })
        .collect();
    feed(&mut s, &fan);
    let before = log.lock().unwrap().fed;
    feed(&mut s, &fan[..30 * SECOND]);
    assert_eq!(
        log.lock().unwrap().fed,
        before,
        "steady noise no longer wakes the detector"
    );
    // Speech over the fan still does.
    feed(&mut s, &speech(SECOND));
    assert!(log.lock().unwrap().fed > before);
}

#[test]
fn odd_sized_pieces_lose_nothing() {
    let (mut s, _) = session(SECOND / 2);
    let mut audio = speech(2 * SECOND);
    audio.extend(quiet(2 * SECOND));
    let events: Vec<WakeEvent> = audio.chunks(333).flat_map(|c| s.feed(c)).collect();
    assert!(events.contains(&WakeEvent::Woke));
    assert!(events.iter().any(|e| matches!(e, WakeEvent::Heard(_))));
    assert!(events
        .iter()
        .any(|e| matches!(e, WakeEvent::Level(l) if *l > 0.5)));
}

#[test]
fn listening_now_takes_a_request_without_the_phrase() {
    let mut s = WakeSession::new(Box::new(crate::wake::OnRequestOnly), WakeTiming::default());
    // The phrase is never heard on its own.
    assert!(feed(&mut s, &speech(SECOND)).is_empty());
    assert_eq!(s.listen_now(), vec![WakeEvent::Woke]);
    assert!(s.is_listening());
    // Asking again while listening changes nothing.
    assert!(s.listen_now().is_empty());
    let mut events = feed(&mut s, &speech(SECOND));
    events.extend(feed(&mut s, &quiet(SECOND)));
    let heard: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            WakeEvent::Heard(u) => Some(u.samples().len()),
            _ => None,
        })
        .collect();
    assert_eq!(heard.len(), 1, "{events:?}");
    // Nothing from before the request was kept.
    assert!(heard[0] < 2 * SECOND);
    assert!(!s.is_listening());
}

#[test]
fn listening_now_gives_up_when_nothing_is_said() {
    let mut s = WakeSession::new(Box::new(crate::wake::OnRequestOnly), WakeTiming::default());
    s.listen_now();
    let events = feed(&mut s, &quiet(6 * SECOND));
    assert!(events.contains(&WakeEvent::Cancelled), "{events:?}");
}
