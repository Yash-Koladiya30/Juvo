//! Google's Gemini API with the user's own API key.

use serde_json::{json, Value};

use super::remote::{count, Api, Reply};
use super::stream::Framing;
use crate::brain::model::{GenRequest, ModelError};

pub(super) const URL: &str = "https://generativelanguage.googleapis.com";

/// Thinking counts towards the limit, so leave room for it.
const THINKING_ROOM: u32 = 4096;

pub(super) struct Gemini {
    pub model: String,
}

/// "gemini-3.8-flash" → 3.
fn generation(model: &str) -> Option<u32> {
    let rest = model.strip_prefix("gemini-")?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

impl Gemini {
    /// Thinking levels exist from generation 3 on, and older models refuse
    /// the setting. The Flash-Lite models already think as little as they can.
    fn thinks_less_when_asked(&self) -> bool {
        generation(&self.model).is_some_and(|g| g >= 3) && !self.model.contains("flash-lite")
    }
}

impl Api for Gemini {
    fn framing(&self) -> Framing {
        Framing::Events
    }

    fn path(&self) -> String {
        format!(
            "/v1beta/models/{}:streamGenerateContent?alt=sse",
            self.model
        )
    }

    fn body(&self, request: &GenRequest, images: &[String]) -> Value {
        let mut parts: Vec<Value> = images
            .iter()
            .map(|data| json!({"inlineData": {"mimeType": "image/jpeg", "data": data}}))
            .collect();
        parts.push(json!({"text": request.prompt}));
        let mut config = json!({
            "maxOutputTokens": request.max_tokens + THINKING_ROOM,
            "temperature": request.temperature,
        });
        if self.thinks_less_when_asked() {
            config["thinkingConfig"] = json!({"thinkingLevel": "LOW"});
        }
        json!({
            "systemInstruction": {"parts": [{"text": request.system}]},
            "contents": [{"role": "user", "parts": parts}],
            "generationConfig": config,
        })
    }

    fn read(&self, event: &Value, reply: &mut Reply) -> Result<(), ModelError> {
        if event.get("error").is_some_and(|e| !e.is_null()) {
            return Err(ModelError::Backend("the provider had a problem".into()));
        }
        if event["promptFeedback"]["blockReason"].is_string() {
            return Err(ModelError::Refused);
        }
        let candidate = &event["candidates"][0];
        if let Some(parts) = candidate["content"]["parts"].as_array() {
            reply.text = parts
                .iter()
                .filter(|p| p["thought"] != true)
                .filter_map(|p| p["text"].as_str())
                .collect();
        }
        match candidate["finishReason"].as_str() {
            Some("STOP" | "MAX_TOKENS") => reply.finished = true,
            Some("SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII") => {
                return Err(ModelError::Refused)
            }
            Some(_) => return Err(ModelError::Backend("the answer broke off".into())),
            None => {}
        }
        let usage = &event["usageMetadata"];
        reply.prompt_tokens = count(&usage["promptTokenCount"]);
        reply.output_tokens = count(&usage["candidatesTokenCount"])
            .map(|n| n + count(&usage["thoughtsTokenCount"]).unwrap_or(0));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thinking_is_only_turned_down_where_that_works() {
        let level = |m: &str| {
            let api = Gemini { model: m.into() };
            let body = api.body(&GenRequest::new("s", "p"), &[]);
            body["generationConfig"]["thinkingConfig"]["thinkingLevel"].clone()
        };
        assert_eq!(level("gemini-4-carbon"), "LOW");
        assert_eq!(level("gemini-3.8-flash"), "LOW");
        for m in ["gemini-3.5-flash-lite", "gemini-2.5-flash", "gemma-4"] {
            assert_eq!(level(m), Value::Null, "{m}");
        }
    }
}
