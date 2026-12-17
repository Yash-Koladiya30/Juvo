//! Finds AI servers already running on this computer. Only run when the user
//! opens the model settings: it asks a few well-known local ports what they
//! are, and sends nothing but that question.

use std::time::Duration;

use super::base_url::BaseUrl;
use super::connect::server_models;
use super::http::Http;
use super::{Destination, ModelInfo};
use crate::settings::{CloudProvider, CloudProviderKind as Kind};

/// A local server answers at once or is not there.
const TIMEOUT: Duration = Duration::from_millis(800);

/// A server that answered.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub name: String,
    /// Ready to add to the settings. Switched off, with no model chosen.
    pub provider: CloudProvider,
    pub models: Vec<ModelInfo>,
    /// It wants an API key before it lists its models.
    pub needs_key: bool,
}

struct Candidate {
    name: &'static str,
    kind: Kind,
    url: &'static str,
    /// Where the provider's own default address is used.
    is_default: bool,
}

const fn other(name: &'static str, url: &'static str) -> Candidate {
    Candidate {
        name,
        kind: Kind::OpenAiCompatible,
        url,
        is_default: false,
    }
}

const CANDIDATES: &[Candidate] = &[
    Candidate {
        name: "Ollama",
        kind: Kind::Ollama,
        url: "http://127.0.0.1:11434",
        is_default: true,
    },
    Candidate {
        name: "LM Studio",
        kind: Kind::LmStudio,
        url: "http://127.0.0.1:1234/v1",
        is_default: true,
    },
    other("Jan", "http://127.0.0.1:1337/v1"),
    other("llama.cpp", "http://127.0.0.1:9931/v1"),
    // llama.cpp until recently, LocalAI and others.
    other("Server on port 8080", "http://127.0.0.1:8080/v1"),
    other("Server on port 8000", "http://127.0.0.1:8000/v1"),
    other("KoboldCpp", "http://127.0.0.1:5001/v1"),
    other("GPT4All", "http://127.0.0.1:4891/v1"),
    other("Docker Model Runner", "http://127.0.0.1:12434/engines/v1"),
];

/// Asks every known port at the same time.
pub fn find_local_servers() -> Vec<Found> {
    find(CANDIDATES)
}

fn find(candidates: &[Candidate]) -> Vec<Found> {
    std::thread::scope(|s| {
        let asked: Vec<_> = candidates.iter().map(|c| s.spawn(|| ask(c))).collect();
        asked
            .into_iter()
            .filter_map(|t| t.join().ok().flatten())
            .collect()
    })
}

fn ask(c: &Candidate) -> Option<Found> {
    let base = BaseUrl::parse(c.url).ok()?;
    let http = Http::with_timeouts(base, Vec::new(), TIMEOUT, TIMEOUT);
    let here = Destination::LocalServer(c.name.into());
    let (models, needs_key) = match server_models(c.kind, &http, &here) {
        Ok(models) => (models, false),
        Err(f) if f.status == Some(401) => (Vec::new(), true),
        Err(_) => return None,
    };
    // Other programs use these ports too. Without a model or a name of its
    // own, there is no telling what answered.
    if models.is_empty() && !needs_key && !c.is_default {
        return None;
    }
    Some(Found {
        name: c.name.into(),
        provider: CloudProvider {
            kind: c.kind,
            enabled: false,
            base_url: (!c.is_default).then(|| c.url.to_owned()),
            model: None,
            send_screenshots: true,
        },
        models,
        needs_key,
    })
}

#[cfg(test)]
mod tests;
