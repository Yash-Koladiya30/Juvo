//! Keeps the microphone open for the wake word and runs the session on its
//! own thread.

use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;

use super::session::{WakeEvent, WakeSession, WakeTiming};
use super::WakeWord;
use crate::platform::{MicEvent, MicSession, Microphone, PlatformError, PlatformResult};

enum Msg {
    Mic(MicEvent),
    ListenNow,
    Cancel,
    Quit,
}

/// Listens for the wake phrase until dropped. The operating system shows
/// its microphone indicator the whole time: that is the honest signal that
/// Juvo is listening for its name.
pub struct WakeListener {
    tx: Sender<Msg>,
    thread: Option<JoinHandle<()>>,
    _mic: MicSession,
}

impl WakeListener {
    /// `on_event` runs on the wake thread, in order. `on_lost` is called
    /// once if the microphone goes away; listening then ends.
    pub fn start(
        mic: &dyn Microphone,
        detector: Box<dyn WakeWord>,
        timing: WakeTiming,
        on_event: impl Fn(WakeEvent) + Send + 'static,
        on_lost: impl FnOnce(PlatformError) + Send + 'static,
    ) -> PlatformResult<Self> {
        let (tx, rx) = mpsc::channel();
        let mic_tx = tx.clone();
        let session = mic.open_microphone(Box::new(move |e| {
            let _ = mic_tx.send(Msg::Mic(e));
        }))?;
        let thread = std::thread::Builder::new()
            .name("juvo-wake".into())
            .spawn(move || {
                let mut wake = WakeSession::new(detector, timing);
                let mut on_lost = Some(on_lost);
                for msg in rx {
                    match msg {
                        Msg::Mic(MicEvent::Samples(s)) => {
                            wake.feed(&s).into_iter().for_each(&on_event)
                        }
                        Msg::Mic(MicEvent::Lost(e)) => {
                            if let Some(f) = on_lost.take() {
                                f(e);
                            }
                            return;
                        }
                        Msg::ListenNow => wake.listen_now().into_iter().for_each(&on_event),
                        Msg::Cancel => wake.cancel(),
                        Msg::Quit => return,
                    }
                }
            })
            .map_err(|e| PlatformError::Os(format!("wake thread: {e}")))?;
        Ok(Self {
            tx,
            thread: Some(thread),
            _mic: session,
        })
    }

    /// Listens for a request now, without the wake phrase (Right Option
    /// pressed twice).
    pub fn listen_now(&self) {
        let _ = self.tx.send(Msg::ListenNow);
    }

    /// Stops gathering a request (Esc, Stop) and waits for the phrase again.
    pub fn cancel(&self) {
        let _ = self.tx.send(Msg::Cancel);
    }
}

impl Drop for WakeListener {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Quit);
        if let Some(t) = self.thread.take() {
            if t.thread().id() != std::thread::current().id() {
                let _ = t.join();
            }
        }
    }
}

/// Lets one detector be shared with the thread that owns the listener.
impl<T: WakeWord + ?Sized> WakeWord for Box<T> {
    fn heard(&mut self, samples: &[f32]) -> bool {
        (**self).heard(samples)
    }

    fn reset(&mut self) {
        (**self).reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::fake::FakePlatform;
    use std::time::Duration;

    struct AfterLoud(usize);
    impl WakeWord for AfterLoud {
        fn heard(&mut self, samples: &[f32]) -> bool {
            let loud = samples.iter().filter(|s| s.abs() > 0.05).count();
            self.0 = self.0.saturating_sub(loud);
            self.0 == 0
        }
        fn reset(&mut self) {}
    }

    #[test]
    fn hears_the_phrase_through_the_microphone_and_closes_it_on_drop() {
        let p = FakePlatform::new();
        let (tx, rx) = mpsc::channel();
        let listener = WakeListener::start(
            &p,
            Box::new(AfterLoud(4_000)),
            WakeTiming::default(),
            move |e| {
                let _ = tx.send(e);
            },
            |_| {},
        )
        .unwrap();
        assert!(p.is_microphone_open());
        p.simulate_sound(&[0.2; 8_000]);
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            WakeEvent::Woke
        );
        listener.cancel();
        drop(listener);
        assert!(!p.is_microphone_open());
    }

    #[test]
    fn a_lost_microphone_is_reported_once() {
        let p = FakePlatform::new();
        let (tx, rx) = mpsc::channel();
        let _listener = WakeListener::start(
            &p,
            Box::new(AfterLoud(usize::MAX)),
            WakeTiming::default(),
            |_| {},
            move |e| {
                let _ = tx.send(e);
            },
        )
        .unwrap();
        let gone = PlatformError::NotFound("microphone".into());
        p.simulate_microphone_lost(gone.clone());
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), gone);
    }
}
