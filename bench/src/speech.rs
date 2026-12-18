//! Speech-to-text benchmark: how well and how fast each speech model hears
//! Juvo-style requests in English and Hindi.
//!
//! The test speech is made on the spot by the operating system's own voices
//! (macOS `say`), so results are repeatable and no recordings are stored.
//! Synthetic voices are easier than real ones: use the numbers to compare
//! models with each other, not as real-world accuracy.

use std::path::Path;
use std::process::Command;
use std::time::Instant;

use juvo_core::ears::{SpeechToText, Utterance};
use juvo_core::models::{Manifest, ModelRole};
use juvo_core::settings::{HardwareTier, SpeechLanguage};
use serde::{Deserialize, Serialize};

use crate::report::Machine;

/// Bump when phrases, voices or scoring change, so results stay comparable.
pub const SPEECH_SUITE: &str = "speech-1";
/// Models within this much of the best accuracy count as equal.
const CLOSE: f64 = 0.05;

pub struct Phrase {
    pub id: &'static str,
    pub language: SpeechLanguage,
    pub voice: &'static str,
    pub text: &'static str,
}

const fn en(id: &'static str, voice: &'static str, text: &'static str) -> Phrase {
    Phrase {
        id,
        language: SpeechLanguage::English,
        voice,
        text,
    }
}

const fn hi(id: &'static str, text: &'static str) -> Phrase {
    Phrase {
        id,
        language: SpeechLanguage::Hindi,
        voice: "Lekha",
        text,
    }
}

/// US, British and Indian English voices, and a Hindi voice.
pub const PHRASES: &[Phrase] = &[
    en("en-open-app", "Samantha", "Open the calculator."),
    en("en-scroll", "Daniel", "Scroll down a little."),
    en(
        "en-settings",
        "Rishi",
        "Open settings and turn on dark mode.",
    ),
    en(
        "en-reply",
        "Samantha",
        "Reply to the latest email from my manager and attach the invoice.",
    ),
    en(
        "en-rename",
        "Daniel",
        "Rename the files in this folder to include today's date.",
    ),
    en(
        "en-teach",
        "Rishi",
        "Show me how to add a page number in this document.",
    ),
    en(
        "en-copy",
        "Samantha",
        "Copy the totals from this spreadsheet into a new email.",
    ),
    en("en-stop", "Daniel", "Juvo, stop."),
    en(
        "en-volume",
        "Rishi",
        "Turn the volume down and pause the music.",
    ),
    en(
        "en-search",
        "Samantha",
        "Search for flights from Toronto to Mumbai next Friday.",
    ),
    hi("hi-screenshot", "स्क्रीनशॉट लो"),
    hi("hi-open-app", "कैलकुलेटर खोलो"),
    hi("hi-scroll", "नीचे स्क्रॉल करो"),
    hi("hi-volume", "आवाज़ कम करो"),
    hi("hi-message", "मेरे मैनेजर को एक नया ईमेल लिखो"),
    hi("hi-stop", "रुको"),
];

/// Words for comparison: lowercase, no punctuation, Hindi spelling variants
/// (nukta, chandrabindu) folded together.
pub fn words(text: &str) -> Vec<String> {
    let folded: String = text
        .chars()
        .filter(|c| *c != '\u{093C}' && *c != '\'' && *c != '’')
        .map(|c| match c {
            '\u{0901}' => '\u{0902}',
            // The danda and double danda are Hindi full stops.
            '\u{0964}' | '\u{0965}' => ' ',
            c if c.is_alphanumeric() || ('\u{0900}'..='\u{097F}').contains(&c) => c,
            _ => ' ',
        })
        .flat_map(char::to_lowercase)
        .collect();
    folded.split_whitespace().map(str::to_owned).collect()
}

/// The letters of the words, with single spaces: what accuracy is counted
/// on. Letters are fairer than whole words for Hindi, where one sound has
/// several accepted spellings.
pub fn letters(text: &str) -> Vec<char> {
    words(text).join(" ").chars().collect()
}

/// Errors (substitutions, insertions, deletions) between what was said and
/// what was heard.
pub fn errors<T: PartialEq>(said: &[T], heard: &[T]) -> usize {
    let mut row: Vec<usize> = (0..=heard.len()).collect();
    for (i, s) in said.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, h) in heard.iter().enumerate() {
            let substitute = diagonal + usize::from(s != h);
            diagonal = row[j + 1];
            row[j + 1] = substitute.min(row[j] + 1).min(row[j + 1] + 1);
        }
    }
    row[heard.len()]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PhraseRecord {
    pub id: String,
    pub language: SpeechLanguage,
    /// Letters in the phrase and how many were heard wrong.
    pub letters: usize,
    pub errors: usize,
    pub language_right: bool,
    pub audio_ms: f64,
    pub decode_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechReport {
    pub suite: String,
    pub model: String,
    pub juvo_version: String,
    pub recorded_unix: u64,
    pub machine: Machine,
    /// Share of letters heard right, per language and averaged over the two.
    pub english_accuracy: f64,
    pub hindi_accuracy: f64,
    pub accuracy: f64,
    pub language_accuracy: f64,
    /// Decode time for a typical request.
    pub decode_ms_p50: f64,
    /// Decode time ÷ audio length; below 1 is faster than speech.
    pub realtime_factor: f64,
    pub load_ms: f64,
    pub peak_memory_mb: Option<f64>,
    pub phrases: Vec<PhraseRecord>,
}

fn accuracy(records: &[PhraseRecord], language: SpeechLanguage) -> f64 {
    let (letters, errors) = records
        .iter()
        .filter(|r| r.language == language)
        .fold((0, 0), |(w, e), r| {
            (w + r.letters, e + r.errors.min(r.letters))
        });
    if letters == 0 {
        0.0
    } else {
        1.0 - errors as f64 / letters as f64
    }
}

impl SpeechReport {
    pub fn new(
        model: &str,
        machine: Machine,
        load_ms: f64,
        peak: Option<u64>,
        phrases: Vec<PhraseRecord>,
    ) -> Self {
        let (english, hindi) = (
            accuracy(&phrases, SpeechLanguage::English),
            accuracy(&phrases, SpeechLanguage::Hindi),
        );
        let mut decode: Vec<f64> = phrases.iter().map(|p| p.decode_ms).collect();
        decode.sort_by(f64::total_cmp);
        let (audio, spent): (f64, f64) = phrases
            .iter()
            .fold((0.0, 0.0), |(a, d), p| (a + p.audio_ms, d + p.decode_ms));
        let right = phrases.iter().filter(|p| p.language_right).count();
        Self {
            suite: SPEECH_SUITE.into(),
            model: model.into(),
            juvo_version: juvo_core::app_info().version.into(),
            recorded_unix: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            machine,
            english_accuracy: english,
            hindi_accuracy: hindi,
            accuracy: (english + hindi) / 2.0,
            language_accuracy: if phrases.is_empty() {
                0.0
            } else {
                right as f64 / phrases.len() as f64
            },
            decode_ms_p50: decode.get(decode.len() / 2).copied().unwrap_or(0.0),
            realtime_factor: if audio > 0.0 { spent / audio } else { 0.0 },
            load_ms,
            peak_memory_mb: peak.map(|b| (b as f64 / 1e6).round()),
            phrases,
        }
    }

    pub fn render(&self) -> String {
        let mut s = format!(
            "{} on {:?} ({} {}, {:.0} GB)\n  heard right   English {:.0} %   Hindi {:.0} %   language {:.0} %\n  typical request {:.0} ms ({:.2}× real time)   load {:.0} ms   memory {}\n",
            self.model,
            self.machine.tier,
            self.machine.os,
            self.machine.arch,
            self.machine.ram_gb,
            self.english_accuracy * 100.0,
            self.hindi_accuracy * 100.0,
            self.language_accuracy * 100.0,
            self.decode_ms_p50,
            self.realtime_factor,
            self.load_ms,
            self.peak_memory_mb.map_or_else(|| "?".into(), |m| format!("{m:.0} MB")),
        );
        for p in self
            .phrases
            .iter()
            .filter(|p| p.errors > 0 || !p.language_right)
        {
            s.push_str(&format!(
                "  missed {:<14} {} of {} letters wrong{}\n",
                p.id,
                p.errors,
                p.letters,
                if p.language_right {
                    ""
                } else {
                    ", wrong language"
                }
            ));
        }
        s
    }
}

/// Speech from the system's voice as 16 kHz mono.
pub fn say(phrase: &Phrase, dir: &Path) -> Result<Utterance, String> {
    let out = dir.join("say.wav");
    let status = Command::new("/usr/bin/say")
        .args([
            "-v",
            phrase.voice,
            "--file-format=WAVE",
            "--data-format=LEI16@16000",
            "-o",
        ])
        .arg(&out)
        .arg(phrase.text)
        .status()
        .map_err(|_| "the speech benchmark needs the macOS `say` command".to_owned())?;
    if !status.success() {
        return Err(format!(
            "the voice {:?} is not installed (System Settings → Accessibility → Spoken Content → System voice → Manage Voices)",
            phrase.voice
        ));
    }
    let bytes = std::fs::read(&out).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&out);
    let data = bytes
        .windows(4)
        .position(|w| w == b"data")
        .ok_or("unreadable sound file")?
        + 8;
    let samples: Vec<f32> = bytes[data..]
        .chunks_exact(2)
        .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0)
        .collect();
    if samples.is_empty() {
        return Err(format!("the voice {:?} produced no sound", phrase.voice));
    }
    Ok(Utterance::new(samples))
}

/// Runs every phrase through `stt` with both languages allowed, as in the app.
pub fn measure(stt: &dyn SpeechToText, dir: &Path) -> Result<Vec<PhraseRecord>, String> {
    let languages = [SpeechLanguage::English, SpeechLanguage::Hindi];
    // Warm up, so the first phrase is not charged for one-time setup.
    let _ = stt.transcribe(&say(&PHRASES[0], dir)?, &languages);
    let mut records = Vec::new();
    for p in PHRASES {
        let audio = say(p, dir)?;
        let start = Instant::now();
        let t = stt
            .transcribe(&audio, &languages)
            .map_err(|e| e.to_string())?;
        let decode_ms = start.elapsed().as_secs_f64() * 1000.0;
        let (said, heard) = (letters(p.text), letters(&t.text));
        records.push(PhraseRecord {
            id: p.id.into(),
            language: p.language,
            letters: said.len(),
            errors: errors(&said, &heard),
            language_right: t.language == Some(p.language),
            audio_ms: audio.duration().as_secs_f64() * 1000.0,
            decode_ms,
        });
    }
    Ok(records)
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpeechChoice {
    pub tier: HardwareTier,
    pub model: String,
    pub accuracy: f64,
    pub decode_ms_p50: f64,
}

/// The default speech model for every tier measured on its own hardware.
/// A model must recognise speech faster than it is spoken, or every
/// request would wait on it. Among those the best accuracy wins, and among
/// models within 5 points the fastest.
pub fn pick(manifest: &Manifest, reports: &[SpeechReport]) -> Vec<SpeechChoice> {
    let mut choices = Vec::new();
    for tier in [HardwareTier::T1, HardwareTier::T2, HardwareTier::T3] {
        let eligible: Vec<&SpeechReport> = reports
            .iter()
            .filter(|r| r.suite == SPEECH_SUITE && r.machine.tier == tier && r.accuracy > 0.0)
            .filter(|r| r.realtime_factor < 1.0)
            .filter(|r| {
                manifest
                    .get(&r.model)
                    .is_some_and(|m| m.role == ModelRole::SpeechToText && m.tiers.contains(&tier))
            })
            .collect();
        let best = eligible.iter().map(|r| r.accuracy).fold(0.0, f64::max);
        let winner = eligible
            .into_iter()
            .filter(|r| r.accuracy >= best - CLOSE)
            .min_by(|a, b| a.decode_ms_p50.total_cmp(&b.decode_ms_p50));
        if let Some(r) = winner {
            choices.push(SpeechChoice {
                tier,
                model: r.model.clone(),
                accuracy: r.accuracy,
                decode_ms_p50: r.decode_ms_p50,
            });
        }
    }
    choices
}

pub fn apply(manifest: &mut Manifest, choices: &[SpeechChoice]) {
    for c in choices {
        for m in manifest
            .models
            .iter_mut()
            .filter(|m| m.role == ModelRole::SpeechToText)
        {
            m.default_for.retain(|t| *t != c.tier);
            if m.id == c.model {
                m.default_for.push(c.tier);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<String> {
        words(s)
    }

    #[test]
    fn words_ignore_case_punctuation_and_spelling_marks() {
        assert_eq!(w("Juvo, stop."), vec!["juvo", "stop"]);
        assert_eq!(w("today's date"), w("todays date"));
        assert_eq!(w("आवाज़ कम करो।"), w("आवाज कम करो"));
        assert_eq!(w("हाँ"), w("हां"));
    }

    #[test]
    fn errors_count_edits() {
        assert_eq!(
            errors(&w("open the calculator"), &w("Open the calculator.")),
            0
        );
        assert_eq!(errors(&w("open the calculator"), &w("open calculator")), 1);
        assert_eq!(
            errors(&w("open the calculator"), &w("open a calculator now")),
            2
        );
        assert_eq!(errors(&letters("stop"), &[]), 4);
        assert_eq!(errors(&letters("Scroll down."), &letters("scrol down")), 1);
        // One spelling of a Hindi sound for another costs a letter, not the word.
        assert_eq!(errors(&letters("स्क्रॉल करो"), &letters("स्क्रोल करो")), 1);
    }

    fn machine(tier: HardwareTier) -> Machine {
        Machine {
            os: "macos".into(),
            arch: "aarch64".into(),
            ram_gb: 16.0,
            gpus: vec![],
            logical_cpus: 8,
            tier,
        }
    }

    fn record(
        language: SpeechLanguage,
        words: usize,
        errors: usize,
        decode_ms: f64,
    ) -> PhraseRecord {
        PhraseRecord {
            id: "x".into(),
            language,
            letters: words,
            errors,
            language_right: true,
            audio_ms: 2000.0,
            decode_ms,
        }
    }

    fn report(
        model: &str,
        tier: HardwareTier,
        en_errors: usize,
        hi_errors: usize,
        ms: f64,
    ) -> SpeechReport {
        let phrases = vec![
            record(SpeechLanguage::English, 10, en_errors, ms),
            record(SpeechLanguage::Hindi, 10, hi_errors, ms),
        ];
        SpeechReport::new(model, machine(tier), 100.0, None, phrases)
    }

    #[test]
    fn report_numbers() {
        let r = report("m", HardwareTier::T2, 1, 30, 500.0);
        assert!((r.english_accuracy - 0.9).abs() < 1e-9);
        assert_eq!(
            r.hindi_accuracy, 0.0,
            "more errors than words is zero, not negative"
        );
        assert!((r.accuracy - 0.45).abs() < 1e-9);
        assert!((r.realtime_factor - 0.25).abs() < 1e-9);
        assert!(r.render().contains("missed"));
    }

    #[test]
    fn every_phrase_has_a_unique_id_and_words() {
        let mut ids: Vec<&str> = PHRASES.iter().map(|p| p.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), PHRASES.len());
        assert!(PHRASES.iter().all(|p| !words(p.text).is_empty()));
        assert!(PHRASES.iter().any(|p| p.language == SpeechLanguage::Hindi));
    }

    #[test]
    fn picks_best_then_fastest_per_measured_tier() {
        let mut manifest = Manifest::bundled().unwrap();
        let ids: Vec<String> = manifest
            .models
            .iter()
            .filter(|m| m.role == ModelRole::SpeechToText)
            .map(|m| m.id.clone())
            .collect();
        assert!(ids.len() >= 4, "speech candidates in the manifest");
        let reports = vec![
            report(&ids[0], HardwareTier::T2, 4, 6, 100.0), // 50 %: fast but poor
            report(&ids[1], HardwareTier::T2, 1, 1, 300.0), // 90 %
            report(&ids[2], HardwareTier::T2, 0, 1, 900.0), // 95 %: equal within 5 points, slower
            report("not-in-manifest", HardwareTier::T2, 0, 0, 1.0),
            // Perfect, but slower than speech (2 s of audio in 2.5 s): never chosen.
            report(&ids[3], HardwareTier::T2, 0, 0, 2500.0),
        ];
        let choices = pick(&manifest, &reports);
        assert_eq!(choices.len(), 1, "only the measured tier");
        assert_eq!(
            (choices[0].tier, choices[0].model.as_str()),
            (HardwareTier::T2, ids[1].as_str())
        );
        apply(&mut manifest, &choices);
        manifest.validate().unwrap();
        assert_eq!(
            manifest
                .default_for(ModelRole::SpeechToText, HardwareTier::T2)
                .unwrap()
                .id,
            ids[1]
        );
        assert!(manifest
            .default_for(ModelRole::SpeechToText, HardwareTier::T1)
            .is_none());
        // Planner defaults are untouched.
        assert!(manifest
            .default_for(ModelRole::Planner, HardwareTier::T1)
            .is_some());
    }
}
