//! Ollama's own API. Its OpenAI-compatible one cannot set the context size,
//! and Ollama silently cuts off the start of a prompt that does not fit:
//! Juvo's instructions, of all things.

use serde_json::{json, Value};

use super::remote::{count, Api, Reply};
use super::stream::Framing;
use crate::brain::model::{GenRequest, ModelError};

pub(super) const URL: &str = "http://127.0.0.1:11434";

/// Room for models that think although asked not to.
const THINKING_ROOM: u32 = 1024;
/// Changing the context size makes Ollama load the model again, so start
/// with one that fits nearly every screen and only double from there.
const MIN_CONTEXT: u32 = 8192;
/// Generous for English and element lists; Hindi uses more tokens per byte
/// of meaning, but also more bytes.
const BYTES_PER_TOKEN: u32 = 3;
const TOKENS_PER_IMAGE: u32 = 2048;

pub(super) struct Ollama {
    pub model: String,
}

/// Whether Ollama hands this model's requests to its cloud service.
pub(super) fn runs_in_cloud(tag: &Value) -> bool {
    let set = |k: &str| tag[k].as_str().is_some_and(|s| !s.is_empty());
    let name = tag["name"].as_str().unwrap_or_default();
    set("remote_host")
        || set("remote_model")
        || name.ends_with(":cloud")
        || name.ends_with("-cloud")
}

fn context_for(request: &GenRequest, images: usize, output: u32) -> u32 {
    let bytes = u32::try_from(request.system.len() + request.prompt.len()).unwrap_or(u32::MAX);
    let images = u32::try_from(images).unwrap_or(0) * TOKENS_PER_IMAGE;
    let needed = (bytes / BYTES_PER_TOKEN)
        .saturating_add(images)
        .saturating_add(output);
    let mut size = MIN_CONTEXT;
    while size < needed && size < 1 << 18 {
        size *= 2;
    }
    size
}

impl Api for Ollama {
    fn framing(&self) -> Framing {
        Framing::Lines
    }

    fn path(&self) -> String {
        "/api/chat".into()
    }

    fn body(&self, request: &GenRequest, images: &[String]) -> Value {
        let output = request.max_tokens + THINKING_ROOM;
        let mut user = json!({"role": "user", "content": request.prompt});
        if !images.is_empty() {
            user["images"] = json!(images);
        }
        json!({
            "model": self.model,
            "stream": true,
            "think": false,
            "messages": [{"role": "system", "content": request.system}, user],
            "options": {
                "temperature": request.temperature,
                "num_predict": output,
                "num_ctx": context_for(request, images.len(), output),
            },
        })
    }

    fn optional_fields(&self) -> &'static [&'static str] {
        // Older versions do not know it.
        &["think"]
    }

    fn read(&self, event: &Value, reply: &mut Reply) -> Result<(), ModelError> {
        if event.get("error").is_some_and(|e| !e.is_null()) {
            return Err(ModelError::Backend("Ollama had a problem".into()));
        }
        reply.text = event["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .into();
        if event["done"] == true {
            reply.finished = true;
            reply.prompt_tokens = count(&event["prompt_eval_count"]);
            reply.output_tokens = count(&event["eval_count"]);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_models_are_recognised() {
        assert!(!runs_in_cloud(&json!({"name": "qwen3.5:4b"})));
        assert!(!runs_in_cloud(
            &json!({"name": "cloudy:4b", "remote_host": ""})
        ));
        assert!(runs_in_cloud(&json!({"name": "gemma4:cloud"})));
        assert!(runs_in_cloud(&json!({"name": "gpt-oss:120b-cloud"})));
        assert!(runs_in_cloud(
            &json!({"name": "mine", "remote_host": "https://ollama.com:443"})
        ));
    }

    #[test]
    fn long_screens_get_a_bigger_context() {
        let small = GenRequest::new("rules", "short");
        assert_eq!(context_for(&small, 0, 1424), 8192);
        let big = GenRequest::new("rules", "x".repeat(40_000));
        assert_eq!(context_for(&big, 0, 1424), 16_384);
        assert_eq!(context_for(&small, 4, 1424), 16_384);
    }
}
