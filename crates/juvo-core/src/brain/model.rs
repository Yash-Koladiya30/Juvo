//! The language/vision model interface the planner talks to. Local
//! llama.cpp models (`juvo-llm`) and optional cloud providers implement it;
//! tests use [`ScriptedModel`].

use std::ops::ControlFlow;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// An image for vision models: tightly packed RGB8.
#[derive(Clone)]
pub struct ImageInput {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

impl std::fmt::Debug for ImageInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print pixels.
        f.debug_struct("ImageInput")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct GenRequest {
    pub system: String,
    pub prompt: String,
    pub images: Vec<ImageInput>,
    pub max_tokens: u32,
    pub temperature: f32,
    /// Optional GBNF grammar constraining the output.
    pub grammar: Option<String>,
}

impl GenRequest {
    pub fn new(system: impl Into<String>, prompt: impl Into<String>) -> Self {
        Self {
            system: system.into(),
            prompt: prompt.into(),
            images: Vec::new(),
            max_tokens: 512,
            temperature: 0.0,
            grammar: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GenStats {
    pub prompt_tokens: u32,
    pub output_tokens: u32,
    pub time_to_first_token: Option<Duration>,
    /// The model's own time, without time spent in the caller's callback.
    pub total: Duration,
}

impl GenStats {
    pub fn tokens_per_second(&self) -> f64 {
        let secs = self
            .total
            .saturating_sub(self.time_to_first_token.unwrap_or_default())
            .as_secs_f64();
        if secs > 0.0 {
            f64::from(self.output_tokens) / secs
        } else {
            0.0
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ModelError {
    #[error("model not loaded")]
    NotLoaded,
    #[error("this model cannot read images")]
    NoVision,
    #[error("prompt is too long for the model's context")]
    ContextOverflow,
    #[error("cannot reach {0}")]
    Unreachable(String),
    #[error("the API key was not accepted")]
    Unauthorized,
    #[error("sign in with ChatGPT again")]
    SignedOut,
    #[error("this ChatGPT account cannot be used here; check its plan and settings")]
    PlanUnavailable,
    #[error("the provider does not offer this model")]
    UnknownModel,
    #[error("the provider is limiting requests, or the account is out of credit")]
    RateLimited,
    #[error("the provider is overloaded")]
    Overloaded,
    #[error("the model declined this request")]
    Refused,
    #[error("the model took too long to answer")]
    Timeout,
    /// Never put a provider's own error text here: it can repeat the prompt.
    #[error("model error: {0}")]
    Backend(String),
}

impl ModelError {
    /// Asking again about a fresh look at the screen cannot help.
    pub fn is_lasting(&self) -> bool {
        match self {
            ModelError::NotLoaded
            | ModelError::NoVision
            | ModelError::Unreachable(_)
            | ModelError::Unauthorized
            | ModelError::SignedOut
            | ModelError::PlanUnavailable
            | ModelError::UnknownModel
            | ModelError::RateLimited
            | ModelError::Overloaded
            | ModelError::Refused => true,
            ModelError::ContextOverflow | ModelError::Timeout | ModelError::Backend(_) => false,
        }
    }
}

/// A text (optionally vision) model that streams its output.
pub trait Model: Send + Sync {
    fn name(&self) -> &str;
    fn supports_vision(&self) -> bool;
    /// Streams output pieces to `on_text`; return `Break` to stop early.
    fn generate(
        &self,
        request: &GenRequest,
        on_text: &mut dyn FnMut(&str) -> ControlFlow<()>,
    ) -> Result<GenStats, ModelError>;
}

/// Test model that replays scripted responses in order, in small chunks.
pub struct ScriptedModel {
    responses: Mutex<Vec<String>>,
    pub requests: Mutex<Vec<GenRequest>>,
    chunk: usize,
}

impl ScriptedModel {
    pub fn new(responses: impl IntoIterator<Item = impl Into<String>>) -> Self {
        let mut r: Vec<String> = responses.into_iter().map(Into::into).collect();
        r.reverse();
        Self {
            responses: Mutex::new(r),
            requests: Mutex::new(Vec::new()),
            chunk: 7,
        }
    }
}

impl Model for ScriptedModel {
    fn name(&self) -> &str {
        "scripted"
    }

    fn supports_vision(&self) -> bool {
        true
    }

    fn generate(
        &self,
        request: &GenRequest,
        on_text: &mut dyn FnMut(&str) -> ControlFlow<()>,
    ) -> Result<GenStats, ModelError> {
        let start = Instant::now();
        self.requests
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(request.clone());
        let text = self
            .responses
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop()
            .ok_or_else(|| ModelError::Backend("script exhausted".into()))?;
        let chars: Vec<char> = text.chars().collect();
        let mut out = 0;
        for piece in chars.chunks(self.chunk) {
            out += 1;
            if on_text(&piece.iter().collect::<String>()).is_break() {
                break;
            }
        }
        Ok(GenStats {
            prompt_tokens: (request.prompt.len() / 4) as u32,
            output_tokens: out,
            time_to_first_token: Some(Duration::ZERO),
            total: start.elapsed(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripted_model_streams_and_records() {
        let m = ScriptedModel::new(["hello world, this is long", "second"]);
        let mut got = String::new();
        let stats = m
            .generate(&GenRequest::new("sys", "hi"), &mut |t| {
                got.push_str(t);
                ControlFlow::Continue(())
            })
            .unwrap();
        assert_eq!(got, "hello world, this is long");
        assert!(stats.output_tokens > 1);
        let mut first = String::new();
        m.generate(&GenRequest::new("s", "p"), &mut |t| {
            first.push_str(t);
            ControlFlow::Break(())
        })
        .unwrap();
        assert_eq!(first, "second");
        assert!(m
            .generate(&GenRequest::new("s", "p"), &mut |_| ControlFlow::Continue(
                ()
            ))
            .is_err());
        assert_eq!(m.requests.lock().unwrap().len(), 3);
    }

    #[test]
    fn image_debug_hides_pixels() {
        let img = ImageInput {
            width: 1,
            height: 1,
            rgb: vec![1, 2, 3],
        };
        assert!(!format!("{img:?}").contains("rgb"));
    }
}
