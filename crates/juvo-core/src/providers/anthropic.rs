//! Anthropic's Messages API with the user's own API key.

use serde_json::{json, Value};

use super::remote::{count, Api, Reply};
use super::stream::Framing;
use crate::brain::model::{GenRequest, ModelError};

pub(super) const URL: &str = "https://api.anthropic.com";
pub(super) const VERSION: &str = "2026-10-21";
pub(super) const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";

/// Thinking counts towards the limit, so leave room for it.
const THINKING_ROOM: u32 = 4096;

pub(super) struct Anthropic {
    pub model: String,
    /// The model accepts `output_config.effort`.
    pub has_effort: bool,
}

/// Models whose safety checks can decline a harmless request by mistake, and
/// for which Anthropic then offers to answer with another of its models.
pub(super) fn has_fallback(model: &str) -> bool {
    matches!(
        model,
        "claude-fable-5-2"
            | "claude-fable-5-1"
            | "claude-opus-5-5"
            | "claude-opus-5"
            | "claude-sonnet-5-5"
    )
}

impl Api for Anthropic {
    fn framing(&self) -> Framing {
        Framing::Events
    }

    fn path(&self) -> String {
        "/v1/messages".into()
    }

    fn body(&self, request: &GenRequest, images: &[String]) -> Value {
        let mut content: Vec<Value> = images
            .iter()
            .map(|data| {
                json!({"type": "image", "source": {
                    "type": "base64", "media_type": "image/jpeg", "data": data
                }})
            })
            .collect();
        content.push(json!({"type": "text", "text": request.prompt}));
        let mut body = json!({
            "model": self.model,
            "max_tokens": request.max_tokens + THINKING_ROOM,
            "stream": true,
            // The instructions are the same every turn: read them once.
            "system": [{
                "type": "text",
                "text": request.system,
                "cache_control": {"type": "ephemeral"}
            }],
            "messages": [{"role": "user", "content": content}],
        });
        if self.has_effort {
            // Picking the next clicks is simple work, and the user is waiting.
            body["output_config"] = json!({"effort": "low"});
        }
        if has_fallback(&self.model) {
            body["fallbacks"] = json!("default");
        }
        body
    }

    fn read(&self, event: &Value, reply: &mut Reply) -> Result<(), ModelError> {
        match event["type"].as_str().unwrap_or_default() {
            "message_start" => {
                let usage = &event["message"]["usage"];
                let total = [
                    "input_tokens",
                    "cache_read_input_tokens",
                    "cache_creation_input_tokens",
                ]
                .iter()
                .filter_map(|k| count(&usage[k]))
                .sum();
                reply.prompt_tokens = Some(total);
            }
            "content_block_delta" if event["delta"]["type"] == "text_delta" => {
                reply.text = event["delta"]["text"].as_str().unwrap_or_default().into();
            }
            "message_delta" => {
                reply.output_tokens = count(&event["usage"]["output_tokens"]);
                if event["delta"]["stop_reason"] == "refusal" {
                    return Err(ModelError::Refused);
                }
            }
            "message_stop" => reply.finished = true,
            "error" => {
                return Err(match event["error"]["type"].as_str().unwrap_or_default() {
                    "overloaded_error" => ModelError::Overloaded,
                    "rate_limit_error" => ModelError::RateLimited,
                    _ => ModelError::Backend("the provider had a problem".into()),
                })
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampling_settings_are_never_sent() {
        // This API version refuses them on every model.
        let api = Anthropic {
            model: "claude-opus-5-5".into(),
            has_effort: true,
        };
        let body = api.body(&GenRequest::new("rules", "go"), &["QUJD".into()]);
        for f in ["temperature", "top_p", "top_k", "thinking"] {
            assert!(body.get(f).is_none(), "{f}");
        }
        assert_eq!(body["output_config"]["effort"], "low");
        assert_eq!(body["fallbacks"], "default");
        assert_eq!(body["messages"][0]["content"][0]["type"], "image");
        assert_eq!(body["messages"][0]["content"][1]["text"], "go");
    }

    #[test]
    fn older_models_get_a_plain_request() {
        let api = Anthropic {
            model: "claude-haiku-4-5".into(),
            has_effort: false,
        };
        let body = api.body(&GenRequest::new("rules", "go"), &[]);
        assert!(body.get("output_config").is_none());
        assert!(body.get("fallbacks").is_none());
    }
}
