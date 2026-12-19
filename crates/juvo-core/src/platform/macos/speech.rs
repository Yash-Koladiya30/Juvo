//! The Mac's own speech recogniser (Apple's Speech framework).
//!
//! Every request forces on-device recognition: a language this Mac cannot
//! recognise without the network is left out, never sent to Apple. Juvo
//! downloads nothing for it; macOS keeps its own models. The recording is
//! handed over in memory and nothing is written to disk.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Mutex;
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::AllocAnyThread;
use objc2_avf_audio::{AVAudioCommonFormat, AVAudioFormat, AVAudioPCMBuffer};
use objc2_foundation::{NSError, NSLocale, NSOperationQueue, NSString};
use objc2_speech::{
    SFSpeechAudioBufferRecognitionRequest, SFSpeechRecognitionResult, SFSpeechRecognitionTask,
    SFSpeechRecognitionTaskHint, SFSpeechRecognizer, SFSpeechRecognizerAuthorizationStatus,
};

use crate::ears::{clean_transcript, SpeechToText, SttError, Transcript, Utterance, SAMPLE_RATE};
use crate::platform::PermissionStatus;
use crate::settings::SpeechLanguage;

/// Longest wait for one recognition. On-device results take well under a
/// second for a spoken request; this only guards against a lost callback.
const RECOGNITION_TIMEOUT: Duration = Duration::from_secs(20);

/// Longest wait for the user to answer the system's permission question.
const PERMISSION_TIMEOUT: Duration = Duration::from_secs(120);

/// Shorter than this is a click of the key, not speech.
const SHORTEST_SPEECH_SECS: f32 = 0.2;

/// The Mac's own recogniser. See the module docs.
#[derive(Debug, Default, Clone, Copy)]
pub struct MacSpeech;

impl MacSpeech {
    pub fn new() -> Self {
        Self
    }

    /// Those of `wanted` this Mac can recognise without the network, in the
    /// same order.
    pub fn languages(&self, wanted: &[SpeechLanguage]) -> Vec<SpeechLanguage> {
        let current = current_locale();
        wanted
            .iter()
            .copied()
            .filter(|&lang| recognizer(&locale_for(lang, &current)).is_some())
            .collect()
    }
}

/// Whether Juvo may use speech recognition.
pub fn speech_permission() -> PermissionStatus {
    // SAFETY: a class method with no arguments.
    permission(unsafe { SFSpeechRecognizer::authorizationStatus() })
}

/// Shows the system's question (once; later calls only read the answer).
/// The answer is read with [`speech_permission`] afterwards.
pub fn ask_speech_permission() {
    let done = RcBlock::new(|_status: SFSpeechRecognizerAuthorizationStatus| {});
    // SAFETY: the framework copies the block; Info.plist carries
    // NSSpeechRecognitionUsageDescription, without which macOS ends the app.
    unsafe { SFSpeechRecognizer::requestAuthorization(&done) };
}

/// Asks and waits for the user's answer.
fn ask_and_wait() -> PermissionStatus {
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(Some(tx));
    let done = RcBlock::new(move |status: SFSpeechRecognizerAuthorizationStatus| {
        if let Some(tx) = tx.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = tx.send(permission(status));
        }
    });
    // SAFETY: as in `ask_speech_permission`.
    unsafe { SFSpeechRecognizer::requestAuthorization(&done) };
    rx.recv_timeout(PERMISSION_TIMEOUT)
        .unwrap_or(PermissionStatus::NotDetermined)
}

fn permission(status: SFSpeechRecognizerAuthorizationStatus) -> PermissionStatus {
    match status {
        SFSpeechRecognizerAuthorizationStatus::Authorized => PermissionStatus::Granted,
        SFSpeechRecognizerAuthorizationStatus::NotDetermined => PermissionStatus::NotDetermined,
        // Refused, or restricted by an administrator.
        _ => PermissionStatus::Denied,
    }
}

fn current_locale() -> String {
    NSLocale::currentLocale().localeIdentifier().to_string()
}

/// The locale to recognise `lang` in. English follows the Mac's own region
/// when that is an English one (en_IN, en_GB…), so accents match.
fn locale_for(lang: SpeechLanguage, current: &str) -> String {
    match lang {
        SpeechLanguage::English if current.starts_with("en") => current.replace('_', "-"),
        SpeechLanguage::English => "en-US".into(),
        SpeechLanguage::Hindi => "hi-IN".into(),
    }
}

/// A recogniser for `locale` that works on this Mac without the network.
fn recognizer(locale: &str) -> Option<Retained<SFSpeechRecognizer>> {
    let locale = NSLocale::initWithLocaleIdentifier(NSLocale::alloc(), &NSString::from_str(locale));
    // SAFETY: a valid locale object.
    let r = unsafe { SFSpeechRecognizer::initWithLocale(SFSpeechRecognizer::alloc(), &locale) }?;
    // SAFETY: plain property reads.
    unsafe { r.supportsOnDeviceRecognition() && r.isAvailable() }.then_some(r)
}

/// What one recognition gave: the words and how sure Apple was of them.
#[derive(Debug, Clone, PartialEq)]
struct Heard {
    text: String,
    confidence: f32,
}

/// One recognition in flight. Everything it needs stays alive until it ends.
struct Running {
    lang: SpeechLanguage,
    answer: Receiver<Result<Heard, SttError>>,
    task: Retained<SFSpeechRecognitionTask>,
    _recognizer: Retained<SFSpeechRecognizer>,
    _request: Retained<SFSpeechAudioBufferRecognitionRequest>,
}

/// "No speech detected" and its relatives: nothing was said, not a failure.
fn is_no_speech(domain: &str, code: isize) -> bool {
    domain == "kAFAssistantErrorDomain" && matches!(code, 203 | 1107 | 1110)
}

/// The audio as one 16 kHz mono buffer.
fn pcm_buffer(samples: &[f32]) -> Result<Retained<AVAudioPCMBuffer>, SttError> {
    let failed = || SttError::Backend("Apple speech: the audio could not be prepared".into());
    let frames = u32::try_from(samples.len()).map_err(|_| failed())?;
    // SAFETY: a standard float format; AVFAudio returns nil on bad values.
    let format = unsafe {
        AVAudioFormat::initWithCommonFormat_sampleRate_channels_interleaved(
            AVAudioFormat::alloc(),
            AVAudioCommonFormat::PCMFormatFloat32,
            f64::from(SAMPLE_RATE),
            1,
            false,
        )
    }
    .ok_or_else(failed)?;
    // SAFETY: a PCM format and a capacity that fits in a u32.
    let buffer = unsafe {
        AVAudioPCMBuffer::initWithPCMFormat_frameCapacity(
            AVAudioPCMBuffer::alloc(),
            &format,
            frames,
        )
    }
    .ok_or_else(failed)?;
    // SAFETY: a non-interleaved float buffer has one channel pointer per
    // channel, each with room for `frames` samples.
    unsafe {
        let channels = buffer.floatChannelData();
        if channels.is_null() {
            return Err(failed());
        }
        let first = (*channels).as_ptr();
        std::ptr::copy_nonoverlapping(samples.as_ptr(), first, samples.len());
        buffer.setFrameLength(frames);
    }
    Ok(buffer)
}

/// Starts recognising `samples` as `lang`; `None` when this Mac cannot do
/// that language on device.
fn start(
    lang: SpeechLanguage,
    current: &str,
    samples: &[f32],
) -> Result<Option<Running>, SttError> {
    let Some(recognizer) = recognizer(&locale_for(lang, current)) else {
        return Ok(None);
    };
    let buffer = pcm_buffer(samples)?;
    // SAFETY: setting up a fresh request and the queue answers arrive on,
    // so they never wait for the main thread.
    let request = unsafe {
        recognizer.setQueue(&NSOperationQueue::new());
        let request = SFSpeechAudioBufferRecognitionRequest::new();
        request.setRequiresOnDeviceRecognition(true);
        request.setShouldReportPartialResults(false);
        request.setAddsPunctuation(true);
        request.setTaskHint(SFSpeechRecognitionTaskHint::Dictation);
        request.appendAudioPCMBuffer(&buffer);
        request.endAudio();
        request
    };
    let (tx, answer): (Sender<Result<Heard, SttError>>, _) = mpsc::channel();
    let tx = Mutex::new(Some(tx));
    let handler = RcBlock::new(
        move |result: *mut SFSpeechRecognitionResult, error: *mut NSError| {
            // SAFETY: the framework passes valid objects or nil.
            let (result, error) = unsafe { (result.as_ref(), error.as_ref()) };
            let outcome = match (result, error) {
                (Some(r), _) if unsafe { r.isFinal() } => Some(Ok(heard(r))),
                (_, Some(e)) if is_no_speech(&e.domain().to_string(), e.code()) => {
                    Some(Ok(Heard {
                        text: String::new(),
                        confidence: 0.0,
                    }))
                }
                (_, Some(e)) => Some(Err(SttError::Backend(format!(
                    "Apple speech failed (code {})",
                    e.code()
                )))),
                _ => None,
            };
            if let Some(outcome) = outcome {
                if let Some(tx) = tx.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    let _ = tx.send(outcome);
                }
            }
        },
    );
    // SAFETY: a configured request; the framework copies the block.
    let task = unsafe { recognizer.recognitionTaskWithRequest_resultHandler(&request, &handler) };
    Ok(Some(Running {
        lang,
        answer,
        task,
        _recognizer: recognizer,
        _request: request,
    }))
}

fn heard(result: &SFSpeechRecognitionResult) -> Heard {
    // SAFETY: plain property reads on a final result.
    unsafe {
        let best = result.bestTranscription();
        let segments = best.segments();
        let scores: Vec<f32> = segments.iter().map(|s| s.confidence()).collect();
        Heard {
            text: best.formattedString().to_string(),
            confidence: mean(&scores),
        }
    }
}

fn mean(xs: &[f32]) -> f32 {
    if xs.is_empty() {
        0.0
    } else {
        xs.iter().sum::<f32>() / xs.len() as f32
    }
}

/// With several languages each recogniser gives its version; the surest
/// one with words wins, and the user's first language on a tie.
fn pick(results: Vec<(SpeechLanguage, Heard)>) -> Transcript {
    let mut best: Option<(SpeechLanguage, Heard)> = None;
    for (lang, h) in results {
        if h.text.trim().is_empty() {
            continue;
        }
        if best
            .as_ref()
            .is_none_or(|(_, b)| h.confidence > b.confidence)
        {
            best = Some((lang, h));
        }
    }
    match best {
        Some((lang, h)) => Transcript {
            text: clean_transcript(&h.text),
            language: Some(lang),
        },
        None => Transcript::default(),
    }
}

impl SpeechToText for MacSpeech {
    fn name(&self) -> &str {
        "apple-speech"
    }

    fn transcribe(
        &self,
        audio: &Utterance,
        languages: &[SpeechLanguage],
    ) -> Result<Transcript, SttError> {
        let samples = audio.samples();
        if (samples.len() as f32) < SHORTEST_SPEECH_SECS * SAMPLE_RATE as f32 {
            return Ok(Transcript::default());
        }
        // The system asks the first time Juvo really needs it: right after
        // the user first speaks.
        let allowed = match speech_permission() {
            PermissionStatus::NotDetermined => ask_and_wait(),
            status => status,
        };
        if allowed != PermissionStatus::Granted {
            return Err(SttError::Backend(
                "Speech Recognition is not allowed for Juvo".into(),
            ));
        }
        let current = current_locale();
        let mut running = Vec::new();
        for &lang in languages {
            if let Some(r) = start(lang, &current, samples)? {
                running.push(r);
            }
        }
        if running.is_empty() {
            return Err(SttError::Backend(
                "this Mac cannot recognise these languages on device".into(),
            ));
        }
        let mut results = Vec::new();
        let mut failure = None;
        for r in running {
            match r.answer.recv_timeout(RECOGNITION_TIMEOUT) {
                Ok(Ok(h)) => results.push((r.lang, h)),
                Ok(Err(e)) => failure = Some(e),
                Err(_) => {
                    // SAFETY: cancelling a running task.
                    unsafe { r.task.cancel() };
                    failure = Some(SttError::Backend("Apple speech took too long".into()));
                }
            }
        }
        match failure {
            Some(e) if results.is_empty() => Err(e),
            _ => Ok(pick(results)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_follows_the_macs_english_region() {
        assert_eq!(locale_for(SpeechLanguage::English, "en_IN"), "en-IN");
        assert_eq!(locale_for(SpeechLanguage::English, "en_GB"), "en-GB");
        assert_eq!(locale_for(SpeechLanguage::English, "de_DE"), "en-US");
        assert_eq!(locale_for(SpeechLanguage::Hindi, "en_IN"), "hi-IN");
    }

    #[test]
    fn nothing_said_is_not_a_failure() {
        assert!(is_no_speech("kAFAssistantErrorDomain", 1110));
        assert!(!is_no_speech("kAFAssistantErrorDomain", 1700));
        assert!(!is_no_speech("NSCocoaErrorDomain", 1110));
    }

    #[test]
    fn the_surest_language_with_words_wins() {
        let h = |text: &str, confidence| Heard {
            text: text.into(),
            confidence,
        };
        let t = pick(vec![
            (SpeechLanguage::English, h("open notes", 0.4)),
            (SpeechLanguage::Hindi, h("ओपन नोट्स", 0.9)),
        ]);
        assert_eq!(t.language, Some(SpeechLanguage::Hindi));
        // A tie keeps the user's first language; empty results never win.
        let t = pick(vec![
            (SpeechLanguage::English, h("open notes", 0.5)),
            (SpeechLanguage::Hindi, h("ओपन नोट्स", 0.5)),
        ]);
        assert_eq!(t.language, Some(SpeechLanguage::English));
        let t = pick(vec![
            (SpeechLanguage::English, h("", 0.0)),
            (SpeechLanguage::Hindi, h("स्क्रीनशॉट लो", 0.2)),
        ]);
        assert_eq!(t.text, "स्क्रीनशॉट लो");
        assert_eq!(pick(vec![]), Transcript::default());
    }

    #[test]
    fn permission_statuses() {
        use SFSpeechRecognizerAuthorizationStatus as S;
        assert_eq!(permission(S::Authorized), PermissionStatus::Granted);
        assert_eq!(
            permission(S::NotDetermined),
            PermissionStatus::NotDetermined
        );
        assert_eq!(permission(S::Denied), PermissionStatus::Denied);
        assert_eq!(permission(S::Restricted), PermissionStatus::Denied);
    }

    #[test]
    fn a_click_is_not_sent_to_the_recogniser() {
        // Shorter than the shortest speech: answered without the framework,
        // so this needs no permission.
        let t = MacSpeech::new()
            .transcribe(&Utterance::new(vec![0.0; 800]), &[SpeechLanguage::English])
            .unwrap();
        assert_eq!(t, Transcript::default());
    }

    #[test]
    fn checking_languages_never_asks() {
        // Reads what the Mac supports; never shows the permission question.
        let langs = MacSpeech::new().languages(&[SpeechLanguage::English, SpeechLanguage::Hindi]);
        assert!(langs.len() <= 2);
    }
}
