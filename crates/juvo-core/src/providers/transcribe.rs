//! Speech-to-text by a provider the user chose, instead of the model on
//! this computer. The recording is sent once, when the user has finished
//! speaking, as a WAV file built in memory; it is never written to disk
//! or logged, and neither is the text that comes back.

use base64::prelude::{Engine, BASE64_STANDARD};
use serde_json::{json, Value};

use super::http::Http;
use super::Destination;
use crate::ears::{clean_transcript, SpeechToText, SttError, Transcript, Utterance, SAMPLE_RATE};
use crate::settings::SpeechLanguage;

/// OpenAI's current transcription model.
const OPENAI_MODEL: &str = "gpt-transcribe";
/// Used at OpenRouter unless its list offers nothing by this name.
const OPENROUTER_MODEL: &str = "openai/whisper-large-v3";
/// Shorter than this is a click or a breath, not a request.
const MIN_SAMPLES: usize = SAMPLE_RATE as usize / 5;

enum Style {
    /// A form with the file in it, as OpenAI takes it.
    OpenAi,
    /// JSON with the file as base64, as OpenRouter takes it.
    OpenRouter { model: String },
}

pub struct RemoteStt {
    http: Http,
    style: Style,
    name: String,
}

impl RemoteStt {
    pub(super) fn openai(http: Http, destination: &Destination) -> Self {
        Self {
            http,
            style: Style::OpenAi,
            name: destination.to_string(),
        }
    }

    /// Asks OpenRouter which speech models it has and takes the usual one,
    /// or its first if that one is gone.
    pub(super) fn openrouter(http: Http, destination: &Destination) -> Self {
        let offered: Vec<String> = http
            .get("/audio/transcriptions/models")
            .ok()
            .and_then(|v| {
                let list = v.get("data").cloned().unwrap_or(v);
                Some(
                    list.as_array()?
                        .iter()
                        .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_owned))
                        .collect(),
                )
            })
            .unwrap_or_default();
        let model = if offered.is_empty() || offered.iter().any(|m| m == OPENROUTER_MODEL) {
            OPENROUTER_MODEL.to_owned()
        } else {
            offered[0].clone()
        };
        Self {
            http,
            style: Style::OpenRouter { model },
            name: destination.to_string(),
        }
    }
}

/// The recording as a 16 kHz, mono, 16-bit WAV file.
fn wav(audio: &Utterance) -> Vec<u8> {
    let samples = audio.samples();
    let data = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        #[allow(clippy::cast_possible_truncation)]
        let v = (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// A form with the model's name and the file, and its content type.
fn form(model: &str, file: &[u8]) -> (String, Vec<u8>) {
    const BOUNDARY: &str = "juvo-7d1c0e5a9b3f4c62";
    let mut body = Vec::with_capacity(file.len() + 400);
    for (name, value) in [("model", model), ("response_format", "json")] {
        body.extend_from_slice(
            format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"request.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(file);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={BOUNDARY}"), body)
}

fn code(language: SpeechLanguage) -> &'static str {
    match language {
        SpeechLanguage::English => "en",
        SpeechLanguage::Hindi => "hi",
    }
}

fn language_named(code: &str) -> Option<SpeechLanguage> {
    match code.to_ascii_lowercase().as_str() {
        "en" | "english" => Some(SpeechLanguage::English),
        "hi" | "hindi" => Some(SpeechLanguage::Hindi),
        _ => None,
    }
}

impl SpeechToText for RemoteStt {
    fn name(&self) -> &str {
        &self.name
    }

    fn transcribe(
        &self,
        audio: &Utterance,
        languages: &[SpeechLanguage],
    ) -> Result<Transcript, SttError> {
        if audio.samples().len() < MIN_SAMPLES {
            return Ok(Transcript::default());
        }
        let file = wav(audio);
        // One language can be told; with several the service works it out.
        let only = match languages {
            [one] => Some(*one),
            _ => None,
        };
        let answer = match &self.style {
            Style::OpenAi => {
                let (content_type, body) = form(OPENAI_MODEL, &file);
                self.http
                    .post_bytes("/audio/transcriptions", &content_type, &body)
            }
            Style::OpenRouter { model } => {
                let mut body = json!({
                    "model": model,
                    "input_audio": {"data": BASE64_STANDARD.encode(&file), "format": "wav"},
                });
                if let Some(l) = only {
                    body["language"] = json!(code(l));
                }
                self.http.post("/audio/transcriptions", &body)
            }
        }
        // The reason only: never what was sent or what came back.
        .map_err(|f| SttError::Backend(f.error.to_string()))?;
        let text = answer["text"]
            .as_str()
            .map(clean_transcript)
            .unwrap_or_default();
        let heard = answer["languages"][0]["code"]
            .as_str()
            .or_else(|| answer["language"].as_str())
            .and_then(language_named);
        Ok(Transcript {
            text,
            language: heard.or(only),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::base_url::BaseUrl;
    use crate::providers::test_server::{Answer, TestServer};

    fn http(server: &TestServer) -> Http {
        Http::new(
            BaseUrl::parse(&server.url).unwrap(),
            vec![("authorization", "Bearer k".into())],
        )
    }

    fn spoken(seconds: f32) -> Utterance {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let n = (seconds * SAMPLE_RATE as f32) as usize;
        Utterance::new((0..n).map(|i| ((i % 100) as f32 / 100.0) - 0.5).collect())
    }

    const CLOUD: Destination = Destination::ThisDevice;

    #[test]
    fn the_wav_file_is_16_khz_mono_16_bit() {
        let file = wav(&Utterance::new(vec![0.0, 1.0, -1.0, 2.0]));
        assert_eq!(file.len(), 44 + 8);
        assert_eq!(&file[..4], b"RIFF");
        assert_eq!(&file[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(file[24..28].try_into().unwrap()), 16_000);
        assert_eq!(u16::from_le_bytes(file[22..24].try_into().unwrap()), 1);
        assert_eq!(u16::from_le_bytes(file[34..36].try_into().unwrap()), 16);
        let sample =
            |i: usize| i16::from_le_bytes(file[44 + i * 2..46 + i * 2].try_into().unwrap());
        assert_eq!([sample(0), sample(1), sample(2)], [0, i16::MAX, -i16::MAX]);
        // Too loud is clipped, not wrapped round.
        assert_eq!(sample(3), i16::MAX);
    }

    #[test]
    fn openai_gets_a_form_with_the_file_and_gives_the_text() {
        let server = TestServer::start(|_| {
            Answer::json(
                &json!({"text": " Open  the calculator. [BLANK_AUDIO]", "languages": [{"code": "en"}]}),
            )
        });
        let stt = RemoteStt::openai(http(&server), &CLOUD);
        let heard = stt
            .transcribe(
                &spoken(1.0),
                &[SpeechLanguage::English, SpeechLanguage::Hindi],
            )
            .unwrap();
        assert_eq!(heard.text, "Open the calculator.");
        assert_eq!(heard.language, Some(SpeechLanguage::English));
        let sent = &server.requests()[0];
        assert_eq!(
            (sent.method.as_str(), sent.path.as_str()),
            ("POST", "/audio/transcriptions")
        );
        assert!(sent
            .header("content-type")
            .unwrap()
            .starts_with("multipart/form-data; boundary="));
        assert_eq!(sent.header("authorization"), Some("Bearer k"));
        assert!(sent
            .raw
            .contains("name=\"model\"\r\n\r\ngpt-transcribe\r\n"));
        assert!(sent.raw.contains("filename=\"request.wav\""));
        assert!(sent.raw.contains("RIFF"));
    }

    #[test]
    fn openrouter_gets_json_with_one_language_told() {
        let server = TestServer::start(|r| {
            if r.method == "GET" {
                Answer::json(
                    &json!({"data": [{"id": "x/other"}, {"id": "openai/whisper-large-v3"}]}),
                )
            } else {
                Answer::json(&json!({"text": "स्क्रीनशॉट लो"}))
            }
        });
        let stt = RemoteStt::openrouter(http(&server), &CLOUD);
        let heard = stt
            .transcribe(&spoken(1.0), &[SpeechLanguage::Hindi])
            .unwrap();
        assert_eq!(heard.text, "स्क्रीनशॉट लो");
        assert_eq!(heard.language, Some(SpeechLanguage::Hindi));
        let sent = server
            .requests()
            .into_iter()
            .find(|r| r.method == "POST")
            .unwrap();
        assert_eq!(sent.path, "/audio/transcriptions");
        assert_eq!(sent.body["model"], "openai/whisper-large-v3");
        assert_eq!(sent.body["language"], "hi");
        assert_eq!(sent.body["input_audio"]["format"], "wav");
        let file = BASE64_STANDARD
            .decode(sent.body["input_audio"]["data"].as_str().unwrap())
            .unwrap();
        assert_eq!(&file[..4], b"RIFF");
    }

    #[test]
    fn openrouter_takes_what_is_offered_when_the_usual_model_is_gone() {
        let server = TestServer::start(|r| {
            if r.method == "GET" {
                Answer::json(&json!({"data": [{"id": "new/speech"}]}))
            } else {
                Answer::json(&json!({"text": "ok"}))
            }
        });
        let stt = RemoteStt::openrouter(http(&server), &CLOUD);
        stt.transcribe(
            &spoken(1.0),
            &[SpeechLanguage::English, SpeechLanguage::Hindi],
        )
        .unwrap();
        let sent = server
            .requests()
            .into_iter()
            .find(|r| r.method == "POST")
            .unwrap();
        assert_eq!(sent.body["model"], "new/speech");
        // Several languages: none is told.
        assert!(sent.body.get("language").is_none());
    }

    #[test]
    fn a_click_is_not_sent_anywhere() {
        let server = TestServer::start(|_| Answer::json(&json!({"text": "x"})));
        let stt = RemoteStt::openai(http(&server), &CLOUD);
        let heard = stt
            .transcribe(&spoken(0.1), &[SpeechLanguage::English])
            .unwrap();
        assert!(heard.text.is_empty());
        assert!(server.requests().is_empty());
    }

    #[test]
    fn a_refusal_gives_a_reason_without_the_servers_words() {
        let server = TestServer::start(|_| {
            Answer::json(&json!({"error": {"message": "secret detail about the audio"}}))
                .status(401)
        });
        let stt = RemoteStt::openai(http(&server), &CLOUD);
        let error = stt
            .transcribe(&spoken(1.0), &[SpeechLanguage::English])
            .unwrap_err();
        assert!(!error.to_string().contains("secret detail"));
    }
}
