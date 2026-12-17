//! `Microphone` for macOS (CoreAudio) and Windows (WASAPI) through `cpal`.
//! Audio goes straight to the listener in memory.

use std::sync::mpsc::{self, SyncSender};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig};

use super::{
    MicEvent, MicListener, MicSession, Microphone, Permission, PlatformError, PlatformResult,
};
use crate::ears::Resampler;

/// Longest time to wait for a microphone to start.
const START_TIMEOUT: Duration = Duration::from_secs(3);

/// The user's default input device.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsMicrophone;

impl OsMicrophone {
    pub fn new() -> Self {
        Self
    }
}

enum Msg {
    Sound(Vec<f32>),
    Lost(PlatformError),
    Close,
}

fn map_error(e: &cpal::Error) -> PlatformError {
    match e.kind() {
        ErrorKind::PermissionDenied => PlatformError::PermissionDenied(Permission::Microphone),
        ErrorKind::DeviceNotAvailable | ErrorKind::HostUnavailable => {
            PlatformError::NotFound("microphone".into())
        }
        ErrorKind::DeviceBusy => PlatformError::Os("the microphone is in use".into()),
        kind => PlatformError::Os(format!("microphone: {kind:?}")),
    }
}

/// Whether the stream is over, as opposed to a note about a running one.
fn ends_stream(kind: ErrorKind) -> bool {
    !matches!(
        kind,
        ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied
    )
}

fn build<T>(
    device: &cpal::Device,
    config: StreamConfig,
    tx: mpsc::Sender<Msg>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let lost = tx.clone();
    device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            let sound = data.iter().map(|s| f32::from_sample_(*s)).collect();
            let _ = tx.send(Msg::Sound(sound));
        },
        move |e| {
            if ends_stream(e.kind()) {
                let _ = lost.send(Msg::Lost(map_error(&e)));
            }
        },
        Some(START_TIMEOUT),
    )
}

fn open(tx: &mpsc::Sender<Msg>) -> PlatformResult<(cpal::Stream, Resampler)> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or_else(|| PlatformError::NotFound("microphone".into()))?;
    let supported = device.default_input_config().map_err(|e| map_error(&e))?;
    let config = supported.config();
    let tx = tx.clone();
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, config, tx),
        SampleFormat::F64 => build::<f64>(&device, config, tx),
        SampleFormat::I8 => build::<i8>(&device, config, tx),
        SampleFormat::I16 => build::<i16>(&device, config, tx),
        SampleFormat::I24 => build::<cpal::I24>(&device, config, tx),
        SampleFormat::I32 => build::<i32>(&device, config, tx),
        SampleFormat::U8 => build::<u8>(&device, config, tx),
        SampleFormat::U16 => build::<u16>(&device, config, tx),
        _ => return Err(PlatformError::Unsupported("this microphone's format")),
    }
    .map_err(|e| map_error(&e))?;
    stream.play().map_err(|e| map_error(&e))?;
    Ok((
        stream,
        Resampler::new(supported.sample_rate(), supported.channels()),
    ))
}

/// Owns the stream from start to end, and keeps the work off the audio
/// callback, which must never wait.
fn run(
    rx: &mpsc::Receiver<Msg>,
    tx: &mpsc::Sender<Msg>,
    started: &SyncSender<PlatformResult<()>>,
    mut listener: MicListener,
) {
    let (stream, mut resampler) = match open(tx) {
        Ok(v) => v,
        Err(e) => {
            let _ = started.send(Err(e));
            return;
        }
    };
    if started.send(Ok(())).is_err() {
        return;
    }
    for msg in rx {
        match msg {
            Msg::Sound(s) => {
                let out = resampler.push(&s);
                if !out.is_empty() {
                    listener(MicEvent::Samples(out));
                }
            }
            Msg::Lost(e) => {
                listener(MicEvent::Lost(e));
                break;
            }
            Msg::Close => break,
        }
    }
    drop(stream);
}

impl Microphone for OsMicrophone {
    fn open_microphone(&self, listener: MicListener) -> PlatformResult<MicSession> {
        let (tx, rx) = mpsc::channel();
        let (started_tx, started) = mpsc::sync_channel(1);
        let thread_tx = tx.clone();
        std::thread::Builder::new()
            .name("juvo-microphone".into())
            .spawn(move || run(&rx, &thread_tx, &started_tx, listener))
            .map_err(|_| PlatformError::Os("could not start the microphone thread".into()))?;
        // Closes the microphone on every way out of here.
        let session = MicSession::new(move || {
            let _ = tx.send(Msg::Close);
        });
        match started.recv_timeout(START_TIMEOUT + Duration::from_secs(1)) {
            Ok(result) => result.map(|()| session),
            Err(_) => Err(PlatformError::Timeout),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_about_a_running_stream_do_not_end_it() {
        for k in [ErrorKind::DeviceChanged, ErrorKind::Xrun] {
            assert!(!ends_stream(k), "{k:?}");
        }
        for k in [ErrorKind::DeviceNotAvailable, ErrorKind::StreamInvalidated] {
            assert!(ends_stream(k), "{k:?}");
        }
    }

    #[test]
    fn errors_say_what_the_user_can_fix() {
        let map = |k: ErrorKind| map_error(&k.into());
        assert_eq!(
            map(ErrorKind::PermissionDenied),
            PlatformError::PermissionDenied(Permission::Microphone)
        );
        assert!(matches!(
            map(ErrorKind::DeviceNotAvailable),
            PlatformError::NotFound(_)
        ));
    }

    /// Uses the real microphone for a second. Prints only counts and loudness.
    #[test]
    #[ignore = "opens the real microphone; see docs/TESTING.md"]
    fn microphone_smoke() {
        let (tx, rx) = mpsc::channel();
        let begin = std::time::Instant::now();
        let session = OsMicrophone::new()
            .open_microphone(Box::new(move |e| {
                let _ = tx.send(e);
            }))
            .expect("microphone opens");
        let opened = begin.elapsed();
        std::thread::sleep(Duration::from_secs(1));
        drop(session);
        let mut samples = Vec::new();
        while let Ok(e) = rx.recv_timeout(Duration::from_secs(1)) {
            match e {
                MicEvent::Samples(s) => samples.extend(s),
                MicEvent::Lost(e) => panic!("{e}"),
            }
        }
        eprintln!(
            "opened in {opened:?}, {} samples, level {:.2}",
            samples.len(),
            crate::ears::level(&samples)
        );
        assert!((12_000..20_000).contains(&samples.len()));
    }
}
