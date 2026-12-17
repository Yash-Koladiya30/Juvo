//! OpenAI's Responses API, the only one a ChatGPT plan pays for.

use serde_json::{json, Value};

use super::remote::{count, Api, Reply};
use super::stream::Framing;
use crate::brain::model::{GenRequest, ModelError};

pub(super) struct Responses {
    pub model: String,
}

impl Api for Responses {
    fn framing(&self) -> Framing {
        Framing::Events
    }

    fn path(&self) -> String {
        "/responses".into()
    }

    /// With a ChatGPT plan OpenAI refuses output limits and temperature, and
    /// requires `store: false` and streaming.
    fn body(&self, request: &GenRequest, images: &[String]) -> Value {
        let mut content: Vec<Value> = images
            .iter()
            .map(|data| {
                json!({"type": "input_image",
                       "image_url": format!("data:image/jpeg;base64,{data}")})
            })
            .collect();
        content.push(json!({"type": "input_text", "text": request.prompt}));
        json!({
            "model": self.model,
            "instructions": request.system,
            "input": [{"role": "user", "content": content}],
            "reasoning": {"effort": "low"},
            "store": false,
            "stream": true,
        })
    }

    fn optional_fields(&self) -> &'static [&'static str] {
        &["reasoning"]
    }

    fn read(&self, event: &Value, reply: &mut Reply) -> Result<(), ModelError> {
        let response = &event["response"];
        match event["type"].as_str().unwrap_or_default() {
            "response.output_text.delta" => {
                reply.text = event["delta"].as_str().unwrap_or_default().into();
            }
            "response.completed" => {
                reply.finished = true;
                reply.prompt_tokens = count(&response["usage"]["input_tokens"]);
                reply.output_tokens = count(&response["usage"]["output_tokens"]);
            }
            "response.refusal.done" => return Err(ModelError::Refused),
            "response.incomplete" => {
                return Err(match response["incomplete_details"]["reason"].as_str() {
                    Some("content_filter") => ModelError::Refused,
                    _ => ModelError::Backend("the answer broke off".into()),
                })
            }
            "response.failed" => return Err(plan_error(&response["error"])),
            "error" => return Err(plan_error(event)),
            _ => {}
        }
        Ok(())
    }
}

/// Reads the fixed codes OpenAI documents for plan use.
pub(super) fn plan_error(error: &Value) -> ModelError {
    match error["code"].as_str().unwrap_or_default() {
        "subscription_sharing_usage_limit_exceeded" | "rate_limit_exceeded" => {
            ModelError::RateLimited
        }
        "subscription_sharing_user_not_eligible" => ModelError::PlanUnavailable,
        "subscription_sharing_usage_unavailable"
        | "subscription_sharing_user_unavailable"
        | "server_is_overloaded" => ModelError::Overloaded,
        "subscription_sharing_invalid_user" => ModelError::SignedOut,
        "context_length_exceeded" => ModelError::ContextOverflow,
        _ => ModelError::Backend("the provider had a problem".into()),
    }
}
