//! "Hey Juvo": an open-vocabulary keyword spotter (a very small streaming
//! speech model) that listens for the wake phrase only. It produces no
//! transcript of anything else it hears.

use std::path::{Path, PathBuf};

use juvo_core::ears::{SttError, SAMPLE_RATE};
use juvo_core::wake::WakeWord;
use sherpa_onnx::{KeywordSpotter, KeywordSpotterConfig, OnlineStream};

/// The wake phrase in the model's word pieces. One spelling measured
/// better than several: extra spellings compete and lower every score. Every piece must exist in the
/// model's `tokens.txt`: the library aborts the program on an unknown one.
const PHRASES: &[&str] = &[
    "▁HE Y ▁JU VO",
    "▁HE Y ▁JO VO",
    "▁HE Y ▁JU V O",
    "▁HE Y ▁YOU VO",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WakeModelFiles {
    pub encoder: PathBuf,
    pub decoder: PathBuf,
    pub joiner: PathBuf,
    pub tokens: PathBuf,
}

impl WakeModelFiles {
    /// Finds the files in a model folder by their names.
    pub fn in_dir(dir: &Path) -> Result<Self, SttError> {
        let names: Vec<String> = std::fs::read_dir(dir)
            .map_err(|_| SttError::NotInstalled)?
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| !n.starts_with('.') && !n.ends_with(".part"))
            .collect();
        let find = |has: &str, ext: &str| {
            // Prefer the small 8-bit files when both kinds are present.
            let mut hits: Vec<&String> = names
                .iter()
                .filter(|n| n.contains(has) && n.ends_with(ext))
                .collect();
            hits.sort_by_key(|n| !n.contains("int8"));
            hits.first()
                .map(|n| dir.join(n))
                .ok_or(SttError::NotInstalled)
        };
        Ok(Self {
            encoder: find("encoder", ".onnx")?,
            decoder: find("decoder", ".onnx")?,
            joiner: find("joiner", ".onnx")?,
            tokens: find("tokens", ".txt")?,
        })
    }
}

/// How sure the model must be, from the 0.0 (fewest false wakes) to 1.0
/// (most sensitive) setting.
pub fn threshold_for(sensitivity: f32) -> f32 {
    let s = if sensitivity.is_finite() {
        sensitivity.clamp(0.0, 1.0)
    } else {
        0.5
    };
    // 0.2 at the default setting: measured to hear the phrase in most
    // voices with no false wakes; higher bars start missing it.
    0.35 - 0.3 * s
}

/// The keyword list handed to the model.
fn keywords(sensitivity: f32) -> String {
    let threshold = threshold_for(sensitivity);
    PHRASES
        .iter()
        .map(|p| format!("{p} :1.5 #{threshold:.2} @hey_juvo\n"))
        .collect()
}

fn text(p: &Path) -> Result<String, SttError> {
    if !p.is_file() {
        return Err(SttError::NotInstalled);
    }
    p.to_str()
        .map(str::to_owned)
        .ok_or_else(|| SttError::Backend("model path is not valid text".into()))
}

/// Listens to a stream of audio for the wake phrase.
pub struct LocalWake {
    spotter: KeywordSpotter,
    stream: OnlineStream,
}

impl LocalWake {
    pub fn load(files: &WakeModelFiles, sensitivity: f32) -> Result<Self, SttError> {
        Self::load_with(files, keywords(sensitivity))
    }

    fn load_with(files: &WakeModelFiles, keywords: String) -> Result<Self, SttError> {
        let mut config = KeywordSpotterConfig::default();
        config.model_config.transducer.encoder = Some(text(&files.encoder)?);
        config.model_config.transducer.decoder = Some(text(&files.decoder)?);
        config.model_config.transducer.joiner = Some(text(&files.joiner)?);
        config.model_config.tokens = Some(text(&files.tokens)?);
        config.model_config.num_threads = 1;
        config.keywords_buf = Some(keywords);
        let spotter = KeywordSpotter::create(&config)
            .ok_or_else(|| SttError::Backend("could not load the wake word model".into()))?;
        let stream = spotter.create_stream();
        Ok(Self { spotter, stream })
    }
}

impl WakeWord for LocalWake {
    fn heard(&mut self, samples: &[f32]) -> bool {
        self.stream.accept_waveform(SAMPLE_RATE as i32, samples);
        let mut woke = false;
        while self.spotter.is_ready(&self.stream) {
            self.spotter.decode(&self.stream);
            if self
                .spotter
                .get_result(&self.stream)
                .is_some_and(|r| !r.keyword.is_empty())
            {
                woke = true;
                // Start afresh, or the same phrase keeps reporting.
                self.spotter.reset(&self.stream);
            }
        }
        woke
    }

    fn reset(&mut self) {
        self.stream = self.spotter.create_stream();
    }
}
