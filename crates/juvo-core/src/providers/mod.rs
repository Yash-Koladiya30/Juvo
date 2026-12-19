//! Models the user already has: servers on this computer (Ollama, LM Studio,
//! Jan, llama.cpp …) and, if switched on, cloud services with the user's own
//! API key (Anthropic, OpenAI, Gemini, or any OpenAI-compatible address).
//!
//! Everything is off until the user turns it on. Nothing is sent before
//! [`connect`] has worked out where it would go and checked that the user
//! allows that. Keys come from the OS keychain. Nothing here logs prompts,
//! answers or a provider's error text, which can repeat the prompt.
//!
//! A ChatGPT plan can be used through OpenAI's own sign-in ([`chatgpt`]).
//! Juvo never reads the sign-ins of other apps, and Claude and Gemini need an
//! API key, because their terms do not let other apps use a plan.

mod anthropic;
mod base_url;
pub mod chatgpt;
pub mod codex;
mod connect;
pub mod discover;
mod gemini;
mod http;
mod image;
mod ollama;
mod openai;
pub mod openrouter;
mod remote;
mod responses;
mod stream;
#[cfg(test)]
mod test_server;
mod transcribe;
pub mod updates;

pub use base_url::BaseUrl;
pub use connect::{
    can_transcribe, connect, connect_chatgpt, connect_codex, connect_planner, connect_speech,
    list_chatgpt_models, list_codex_models, list_models, ConnectError, Connection,
};
pub use remote::RemoteModel;
pub use transcribe::RemoteStt;

/// Where a request goes. The bar shows this for every request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destination {
    /// Juvo's own model.
    ThisDevice,
    /// Another program on this computer. What that program does with a
    /// request is up to the user's setup of it (LM Studio, for one, can hand
    /// it to the user's other machines), so the label names the program.
    LocalServer(String),
    /// Another computer on the user's network.
    Network(String),
    Cloud(String),
}

impl Destination {
    /// Needs the user's "allow cloud" switch.
    pub fn leaves_device(&self) -> bool {
        matches!(self, Destination::Network(_) | Destination::Cloud(_))
    }
}

impl std::fmt::Display for Destination {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Destination::ThisDevice => f.write_str("On this device"),
            Destination::LocalServer(name) => write!(f, "→ {name} on this device"),
            Destination::Network(host) => write!(f, "→ {host} on your network"),
            Destination::Cloud(name) => write!(f, "→ {name}"),
        }
    }
}

/// A model the user can choose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    /// `None` when the provider does not say.
    pub vision: Option<bool>,
    pub destination: Destination,
}
