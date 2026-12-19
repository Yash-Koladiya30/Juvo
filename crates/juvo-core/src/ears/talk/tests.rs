use std::time::Duration;

use super::*;
use crate::platform::fake::{FakeOp, FakePlatform};
use crate::platform::{GlobalHotkey, HotkeyEvent};
use crate::settings::Hotkey;

struct Rig {
    platform: FakePlatform,
    talk: PushToTalk,
    events: mpsc::Receiver<TalkEvent>,
}

fn rig() -> Rig {
    let platform = FakePlatform::new();
    let (tx, events) = mpsc::channel();
    let shared = Arc::new(platform.clone());
    let talk = PushToTalk::start(shared.clone(), shared, HoldTiming::default(), move |e| {
        let _ = tx.send(e);
    })
    .unwrap();
    platform
        .set_hotkey(&Hotkey::parse("Ctrl+Space").unwrap(), talk.listener())
        .unwrap();
    Rig {
        platform,
        talk,
        events,
    }
}

impl Rig {
    /// Key events carry their own time, so no test has to wait for a hold.
    fn key(&self, state: HotkeyState, ago_ms: u64) {
        self.platform.simulate_hotkey(HotkeyEvent {
            state,
            at: Instant::now() - Duration::from_millis(ago_ms),
        });
    }

    fn next(&self) -> TalkEvent {
        self.events
            .recv_timeout(Duration::from_secs(5))
            .expect("an event")
    }

    fn wait_for_mic(&self, open: bool) {
        for _ in 0..500 {
            if self.platform.is_microphone_open() == open {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("microphone never became open={open}");
    }
}

#[test]
fn a_tap_opens_the_bar_and_drops_the_audio() {
    let r = rig();
    r.key(HotkeyState::Pressed, 50);
    r.key(HotkeyState::Released, 0);
    assert_eq!(r.next(), TalkEvent::Tapped);
    r.wait_for_mic(false);
    assert!(r.events.try_recv().is_err());
}

#[test]
fn holding_records_and_letting_go_hands_it_over() {
    let r = rig();
    r.key(HotkeyState::Pressed, 1_000);
    assert_eq!(r.next(), TalkEvent::Listening);
    r.platform.simulate_sound(&[0.2; 400]);
    r.platform.simulate_sound(&[0.2; 400]);
    assert!(matches!(r.next(), TalkEvent::Level(l) if l > 0.5));
    r.key(HotkeyState::Released, 0);
    let TalkEvent::Heard(u) = r.next() else {
        panic!("expected speech")
    };
    assert_eq!(u.samples(), [0.2; 800]);
    r.wait_for_mic(false);
}

#[test]
fn each_recording_starts_empty() {
    let r = rig();
    for part in [[0.1; 10], [0.3; 10]] {
        r.key(HotkeyState::Pressed, 1_000);
        assert_eq!(r.next(), TalkEvent::Listening);
        r.platform.simulate_sound(&part);
        r.key(HotkeyState::Released, 0);
        assert_eq!(r.next(), TalkEvent::Heard(Utterance::new(part.to_vec())));
    }
}

#[test]
fn cancel_throws_the_recording_away() {
    let r = rig();
    r.key(HotkeyState::Pressed, 1_000);
    assert_eq!(r.next(), TalkEvent::Listening);
    r.platform.simulate_sound(&[0.2; 100]);
    r.talk.cancel();
    assert_eq!(r.next(), TalkEvent::Cancelled);
    r.wait_for_mic(false);
    r.key(HotkeyState::Released, 0);
    // The next hold works and has none of the cancelled audio.
    r.key(HotkeyState::Pressed, 1_000);
    assert_eq!(r.next(), TalkEvent::Listening);
    r.platform.simulate_sound(&[0.1; 5]);
    r.key(HotkeyState::Released, 0);
    assert_eq!(r.next(), TalkEvent::Heard(Utterance::new(vec![0.1; 5])));
}

#[test]
fn without_permission_holding_asks_but_a_tap_still_types() {
    let r = rig();
    r.platform
        .set_permission(Permission::Microphone, PermissionStatus::NotDetermined);
    r.key(HotkeyState::Pressed, 50);
    r.key(HotkeyState::Released, 0);
    assert_eq!(r.next(), TalkEvent::Tapped);
    assert_eq!(
        r.platform.permission_status(Permission::Microphone),
        Ok(PermissionStatus::NotDetermined),
        "a tap must not bring up a microphone prompt"
    );
    assert_eq!(r.platform.microphone_open_count(), 0);

    r.key(HotkeyState::Pressed, 1_000);
    assert_eq!(
        r.next(),
        TalkEvent::Failed(PlatformError::PermissionDenied(Permission::Microphone))
    );
    // The fake grants on request, as a user pressing Allow would.
    r.key(HotkeyState::Released, 0);
    r.key(HotkeyState::Pressed, 1_000);
    assert_eq!(r.next(), TalkEvent::Listening);
}

#[test]
fn denied_permission_never_opens_the_microphone() {
    let r = rig();
    r.platform
        .set_permission(Permission::Microphone, PermissionStatus::Denied);
    r.key(HotkeyState::Pressed, 1_000);
    assert_eq!(
        r.next(),
        TalkEvent::Failed(PlatformError::PermissionDenied(Permission::Microphone))
    );
    assert_eq!(r.platform.microphone_open_count(), 0);
}

#[test]
fn microphone_problems_are_reported_once() {
    let r = rig();
    let gone = PlatformError::NotFound("microphone".into());
    r.platform.fail_next(FakeOp::Microphone, gone.clone());
    r.key(HotkeyState::Pressed, 1_000);
    assert_eq!(r.next(), TalkEvent::Failed(gone.clone()));
    r.key(HotkeyState::Released, 0);

    r.key(HotkeyState::Pressed, 1_000);
    assert_eq!(r.next(), TalkEvent::Listening);
    r.platform.simulate_microphone_lost(gone.clone());
    assert_eq!(r.next(), TalkEvent::Failed(gone));
    r.key(HotkeyState::Released, 0);
    r.key(HotkeyState::Pressed, 50);
    r.key(HotkeyState::Released, 0);
    assert_eq!(r.next(), TalkEvent::Tapped);
}

#[test]
fn a_silent_device_is_not_speech() {
    let r = rig();
    r.key(HotkeyState::Pressed, 1_000);
    assert_eq!(r.next(), TalkEvent::Listening);
    r.key(HotkeyState::Released, 0);
    assert!(matches!(
        r.next(),
        TalkEvent::Failed(PlatformError::NotFound(_))
    ));
}

#[test]
fn dropping_closes_the_microphone() {
    let r = rig();
    r.key(HotkeyState::Pressed, 1_000);
    assert_eq!(r.next(), TalkEvent::Listening);
    assert!(r.platform.is_microphone_open());
    drop(r.talk);
    assert!(!r.platform.is_microphone_open());
}

#[test]
fn what_was_said_so_far_goes_out_once_a_second() {
    let r = rig();
    r.key(HotkeyState::Pressed, 1_000);
    assert_eq!(r.next(), TalkEvent::Listening);
    let so_far = |r: &Rig| loop {
        match r.next() {
            TalkEvent::Level(_) => {}
            TalkEvent::SoFar(u) => return u.samples().len(),
            other => panic!("{other:?}"),
        }
    };
    r.platform.simulate_sound(&[0.2; 16_000]);
    assert_eq!(so_far(&r), 16_000);
    r.platform.simulate_sound(&[0.2; 8_000]);
    r.platform.simulate_sound(&[0.2; 8_000]);
    assert_eq!(so_far(&r), 32_000, "always everything said so far");
    r.key(HotkeyState::Released, 0);
    assert!(matches!(r.next(), TalkEvent::Heard(u) if u.samples().len() == 32_000));
}

impl Rig {
    fn fn_key(&self, state: HotkeyState, ago_ms: u64) {
        self.talk
            .hold_only()
            .key(state, Instant::now() - Duration::from_millis(ago_ms));
    }
}

#[test]
fn holding_fn_talks_like_the_talk_key() {
    let r = rig();
    r.fn_key(HotkeyState::Pressed, 1_000);
    assert_eq!(r.next(), TalkEvent::Listening);
    r.platform.simulate_sound(&[0.2; 400]);
    r.fn_key(HotkeyState::Released, 0);
    loop {
        match r.next() {
            TalkEvent::Level(_) => {}
            TalkEvent::Heard(u) => {
                assert_eq!(u.samples(), [0.2; 400]);
                break;
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    r.wait_for_mic(false);
}

#[test]
fn a_short_press_of_fn_does_nothing() {
    let r = rig();
    r.fn_key(HotkeyState::Pressed, 50);
    r.fn_key(HotkeyState::Released, 0);
    r.wait_for_mic(false);
    std::thread::sleep(Duration::from_millis(50));
    assert!(
        r.events.try_recv().is_err(),
        "no Tapped: macOS uses Fn taps"
    );
}

#[test]
fn fn_in_a_shortcut_is_dropped_quietly() {
    let r = rig();
    // Fn+Delete before Juvo started listening: nothing is reported.
    r.fn_key(HotkeyState::Pressed, 50);
    r.talk.hold_only().abort();
    r.wait_for_mic(false);
    r.fn_key(HotkeyState::Released, 0);
    std::thread::sleep(Duration::from_millis(50));
    assert!(r.events.try_recv().is_err());
}

#[test]
fn fn_never_takes_over_from_the_talk_key() {
    let r = rig();
    r.key(HotkeyState::Pressed, 1_000);
    assert_eq!(r.next(), TalkEvent::Listening);
    // Fn pressed and let go meanwhile: the talk key is still in charge.
    r.fn_key(HotkeyState::Pressed, 500);
    r.fn_key(HotkeyState::Released, 400);
    r.platform.simulate_sound(&[0.1; 10]);
    r.key(HotkeyState::Released, 0);
    loop {
        match r.next() {
            TalkEvent::Level(_) => {}
            TalkEvent::Heard(_) => break,
            other => panic!("unexpected {other:?}"),
        }
    }
}
