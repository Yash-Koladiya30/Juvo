//! Local speech for Juvo through sherpa-onnx (ONNX Runtime).
//!
//! [`LocalStt`] implements `juvo_core::ears::SpeechToText` with a
//! Whisper-class model: a voice detector first cuts the recording down to
//! the parts with speech (so silence is never "recognised" as words), then
//! each part is recognised. Audio and transcripts are never logged.

mod wake;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use juvo_core::ears::{
    clean_transcript, SpeechToText, SttError, Transcript, Utterance, SAMPLE_RATE,
};
use juvo_core::settings::SpeechLanguage;
use sherpa_onnx::{
    OfflineRecognizer, OfflineRecognizerConfig, SileroVadModelConfig, VadModelConfig,
    VoiceActivityDetector,
};

pub use wake::{threshold_for, LocalWake, WakeModelFiles};

/// Whisper reads at most 30 s at a time; parts are kept safely below that.
const MAX_PART_SECONDS: f32 = 25.0;
/// The voice detector works on windows of this many samples at 16 kHz.
const VAD_WINDOW: usize = 512;
/// Kept around each detected part so word edges are not clipped.
const PAD_SAMPLES: usize = SAMPLE_RATE as usize / 5;

/// The files of one speech model on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechModelFiles {
    pub encoder: PathBuf,
    pub decoder: PathBuf,
    pub tokens: PathBuf,
    /// Silero voice detector. Without it the whole recording is recognised.
    pub vad: Option<PathBuf>,
}

impl SpeechModelFiles {
    /// Finds the files in a model folder by their names
    /// (`*encoder*.onnx`, `*decoder*.onnx`, `*tokens.txt`, `*vad*.onnx`).
    pub fn in_dir(dir: &Path) -> Result<Self, SttError> {
        let names: Vec<String> = std::fs::read_dir(dir)
            .map_err(|_| SttError::NotInstalled)?
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| !n.starts_with('.') && !n.ends_with(".part"))
            .collect();
        let find = |has: &str, ext: &str| {
            names
                .iter()
                .find(|n| n.contains(has) && n.ends_with(ext))
                .map(|n| dir.join(n))
        };
        Ok(Self {
            encoder: find("encoder", ".onnx").ok_or(SttError::NotInstalled)?,
            decoder: find("decoder", ".onnx").ok_or(SttError::NotInstalled)?,
            tokens: find("tokens", ".txt").ok_or(SttError::NotInstalled)?,
            vad: find("vad", ".onnx"),
        })
    }
}

fn code(l: SpeechLanguage) -> &'static str {
    match l {
        SpeechLanguage::English => "en",
        SpeechLanguage::Hindi => "hi",
    }
}

fn from_code(c: &str) -> Option<SpeechLanguage> {
    match c {
        "en" => Some(SpeechLanguage::English),
        "hi" => Some(SpeechLanguage::Hindi),
        _ => None,
    }
}

/// Which of the user's languages to use when the model heard `detected`,
/// a language the user did not choose. Short Hindi requests are often
/// heard as a neighbouring language; everything else falls back to the
/// user's first language.
fn nearest_allowed(detected: &str, allowed: &[SpeechLanguage]) -> Option<SpeechLanguage> {
    const NEAR_HINDI: &[&str] = &["ur", "pa", "mr", "ne", "bn", "gu", "sa", "sd"];
    if NEAR_HINDI.contains(&detected) && allowed.contains(&SpeechLanguage::Hindi) {
        return Some(SpeechLanguage::Hindi);
    }
    allowed.first().copied()
}

/// Splits `len` samples into parts of at most `max`, as evenly as possible.
fn even_parts(len: usize, max: usize) -> Vec<(usize, usize)> {
    if len == 0 || max == 0 {
        return Vec::new();
    }
    let n = len.div_ceil(max);
    (0..n).map(|i| (i * len / n, (i + 1) * len / n)).collect()
}

fn path(p: &Path) -> Result<String, SttError> {
    if !p.is_file() {
        return Err(SttError::NotInstalled);
    }
    p.to_str()
        .map(str::to_owned)
        .ok_or_else(|| SttError::Backend("model path is not valid text".into()))
}

fn threads() -> i32 {
    std::thread::available_parallelism().map_or(2, |n| n.get().min(4)) as i32
}

/// A Whisper-class recogniser loaded in memory.
pub struct LocalStt {
    name: String,
    files: SpeechModelFiles,
    /// One recogniser per language setting (`None` = let the model decide),
    /// made on first use. Whisper fixes the language when it is loaded.
    recognizers: Mutex<HashMap<Option<SpeechLanguage>, OfflineRecognizer>>,
    vad: Option<Mutex<VoiceActivityDetector>>,
}

impl LocalStt {
    pub fn load(name: impl Into<String>, files: SpeechModelFiles) -> Result<Self, SttError> {
        for f in [&files.encoder, &files.decoder, &files.tokens] {
            path(f)?;
        }
        let vad = match &files.vad {
            Some(p) => {
                let config = VadModelConfig {
                    silero_vad: SileroVadModelConfig {
                        model: Some(path(p)?),
                        threshold: 0.5,
                        min_silence_duration: 0.5,
                        min_speech_duration: 0.1,
                        window_size: VAD_WINDOW as i32,
                        max_speech_duration: MAX_PART_SECONDS,
                    },
                    sample_rate: SAMPLE_RATE as i32,
                    num_threads: 1,
                    ..VadModelConfig::default()
                };
                let detector = VoiceActivityDetector::create(&config, 120.0)
                    .ok_or_else(|| SttError::Backend("could not load the voice detector".into()))?;
                Some(Mutex::new(detector))
            }
            None => None,
        };
        let stt = Self {
            name: name.into(),
            files,
            recognizers: Mutex::new(HashMap::new()),
            vad,
        };
        // Load now so the first request does not wait and a broken model is reported early.
        stt.with_recognizer(None, |_| ())?;
        Ok(stt)
    }

    fn make_recognizer(
        &self,
        language: Option<SpeechLanguage>,
    ) -> Result<OfflineRecognizer, SttError> {
        let mut config = OfflineRecognizerConfig::default();
        config.model_config.whisper.encoder = Some(path(&self.files.encoder)?);
        config.model_config.whisper.decoder = Some(path(&self.files.decoder)?);
        config.model_config.whisper.language = language.map(|l| code(l).to_owned());
        config.model_config.whisper.task = Some("transcribe".into());
        // -1 lets the library choose; Rust's zero default would mean "none".
        config.model_config.whisper.tail_paddings = -1;
        config.model_config.tokens = Some(path(&self.files.tokens)?);
        config.model_config.num_threads = threads();
        OfflineRecognizer::create(&config)
            .ok_or_else(|| SttError::Backend("could not load the speech model".into()))
    }

    fn with_recognizer<T>(
        &self,
        language: Option<SpeechLanguage>,
        f: impl FnOnce(&OfflineRecognizer) -> T,
    ) -> Result<T, SttError> {
        let mut map = self.recognizers.lock().unwrap_or_else(|e| e.into_inner());
        if let std::collections::hash_map::Entry::Vacant(slot) = map.entry(language) {
            slot.insert(self.make_recognizer(language)?);
        }
        Ok(f(&map[&language]))
    }

    /// The parts of `samples` that hold speech, as sample ranges.
    fn speech_parts(&self, samples: &[f32]) -> Vec<(usize, usize)> {
        let max = (MAX_PART_SECONDS * SAMPLE_RATE as f32) as usize;
        let Some(vad) = &self.vad else {
            return even_parts(samples.len(), max);
        };
        let vad = vad.lock().unwrap_or_else(|e| e.into_inner());
        vad.reset();
        vad.clear();
        for window in samples.chunks(VAD_WINDOW) {
            vad.accept_waveform(window);
        }
        vad.flush();
        let mut heard: Vec<(usize, usize)> = Vec::new();
        while let Some(seg) = vad.front() {
            let start = usize::try_from(seg.start()).unwrap_or(0);
            let end = start + usize::try_from(seg.n()).unwrap_or(0);
            drop(seg);
            vad.pop();
            heard.push((
                start.saturating_sub(PAD_SAMPLES),
                (end + PAD_SAMPLES).min(samples.len()),
            ));
        }
        let (Some(first), Some(last)) = (heard.first(), heard.last()) else {
            return Vec::new();
        };
        // A request that fits in one piece is recognised whole, pauses and
        // all: the model does better with the context than with fragments.
        if last.1 - first.0 <= max {
            return vec![(first.0, last.1)];
        }
        let mut parts = Vec::new();
        for (start, end) in heard {
            for (a, b) in even_parts(end.saturating_sub(start), max) {
                parts.push((start + a, start + b));
            }
        }
        parts
    }

    /// Recognises one part. Returns the text and the language code heard.
    fn recognise(
        &self,
        samples: &[f32],
        language: Option<SpeechLanguage>,
    ) -> Result<(String, String), SttError> {
        self.with_recognizer(language, |r| {
            let stream = r.create_stream();
            // The default allowance (6) cuts short, fast requests off, and
            // Hindi needs several tokens per word. Loops this lets through
            // are removed by `clean_transcript`.
            stream.set_option("max_tokens_per_second", "40");
            stream.accept_waveform(SAMPLE_RATE as i32, samples);
            r.decode(&stream);
            stream.get_result().map(|res| (res.text, res.lang))
        })?
        .ok_or_else(|| SttError::Backend("no result from the speech model".into()))
    }
}

/// Whisper reports languages as `<|en|>` or `en`.
fn lang_code(raw: &str) -> &str {
    raw.trim().trim_start_matches("<|").trim_end_matches("|>")
}

impl SpeechToText for LocalStt {
    fn name(&self) -> &str {
        &self.name
    }

    fn transcribe(
        &self,
        audio: &Utterance,
        languages: &[SpeechLanguage],
    ) -> Result<Transcript, SttError> {
        let samples = audio.samples();
        let parts = self.speech_parts(samples);
        if parts.is_empty() {
            return Ok(Transcript::default());
        }
        // One language: tell the model. Several: let it decide, per request.
        let mut language = match languages {
            [only] => Some(*only),
            _ => None,
        };
        let mut texts = Vec::with_capacity(parts.len());
        for (a, b) in parts {
            let (mut text, heard) = self.recognise(&samples[a..b], language)?;
            if language.is_none() {
                let heard = lang_code(&heard);
                language =
                    from_code(heard).filter(|l| languages.is_empty() || languages.contains(l));
                if language.is_none() {
                    // Heard as a language the user does not speak: redo it in one they do.
                    language = nearest_allowed(heard, languages);
                    if language.is_some() {
                        text = self.recognise(&samples[a..b], language)?.0;
                    }
                }
            }
            texts.push(text);
        }
        Ok(Transcript {
            text: clean_transcript(&texts.join(" ")),
            language,
        })
    }
}

#[cfg(test)]
mod tests;
