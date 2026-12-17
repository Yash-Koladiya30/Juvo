//! OpenAI's chat format: OpenAI itself, LM Studio, and every server that
//! copies it (Jan, llama.cpp, vLLM, LocalAI, many cloud services).

use serde_json::{json, Value};

use super::remote::{count, Api, Reply};
use super::stream::Framing;
use crate::brain::model::{GenRequest, ModelError};

pub(super) const URL: &str = "https://api.openai.com/v1";

/// Thinking counts towards the limit, so leave room for it.
const THINKING_ROOM: u32 = 4096;
const LOCAL_THINKING_ROOM: u32 = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Flavor {
    OpenAi,
    /// A server on this computer or network.
    Local,
    /// Another company's cloud.
    Cloud,
}

pub(super) struct OpenAi {
    pub model: String,
    pub flavor: Flavor,
}

impl Api for OpenAi {
    fn framing(&self) -> Framing {
        Framing::Events
    }

    fn path(&self) -> String {
        "/chat/completions".into()
    }

    fn body(&self, request: &GenRequest, images: &[String]) -> Value {
        // Plain text where possible: some servers only take that.
        let content = if images.is_empty() {
            json!(request.prompt)
        } else {
            let mut parts: Vec<Value> = images
                .iter()
                .map(|data| {
                    json!({"type": "image_url", "image_url": {
                        "url": format!("data:image/jpeg;base64,{data}")
                    }})
                })
                .collect();
            parts.push(json!({"type": "text", "text": request.prompt}));
            json!(parts)
        };
        let mut body = json!({
            "model": self.model,
            "stream": true,
            "stream_options": {"include_usage": true},
            "messages": [
                {"role": "system", "content": request.system},
                {"role": "user", "content": content},
            ],
        });
        match self.flavor {
            Flavor::OpenAi => {
                body["max_completion_tokens"] = json!(request.max_tokens + THINKING_ROOM);
                body["reasoning_effort"] = json!("low");
            }
            Flavor::Local => {
                body["max_tokens"] = json!(request.max_tokens + LOCAL_THINKING_ROOM);
                body["temperature"] = json!(request.temperature);
                // Planning one step does not need the long way round.
                body["chat_template_kwargs"] = json!({"enable_thinking": false});
            }
            Flavor::Cloud => {
                body["max_tokens"] = json!(request.max_tokens + THINKING_ROOM);
                body["temperature"] = json!(request.temperature);
            }
        }
        body
    }

    fn optional_fields(&self) -> &'static [&'static str] {
        &[
            "reasoning_effort",
            "temperature",
            "chat_template_kwargs",
            "stream_options",
        ]
    }

    fn read(&self, event: &Value, reply: &mut Reply) -> Result<(), ModelError> {
        if event.get("error").is_some_and(|e| !e.is_null()) {
            return Err(ModelError::Backend("the server had a problem".into()));
        }
        let choice = &event["choices"][0];
        if let Some(text) = choice["delta"]["content"].as_str() {
            reply.text = text.into();
        }
        match choice["finish_reason"].as_str() {
            Some("content_filter") => return Err(ModelError::Refused),
            Some(_) => reply.finished = true,
            None => {}
        }
        reply.prompt_tokens = count(&event["usage"]["prompt_tokens"]);
        reply.output_tokens = count(&event["usage"]["completion_tokens"]);
        Ok(())
    }
}

/// Leaves out models that cannot chat (speech, pictures, embeddings …).
pub(super) fn can_chat(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    ![
        "embed",
        "whisper",
        "tts",
        "transcribe",
        "audio",
        "realtime",
        "dall-e",
        "image",
        "sora",
        "moderation",
        "rerank",
        "babbage",
        "davinci",
    ]
    .iter()
    .any(|w| id.contains(w))
}
