//! From a provider in the settings to a model Juvo can use.

use std::sync::Arc;

use serde_json::{json, Value};

use super::anthropic::{self, Anthropic};
use super::base_url::{BaseUrl, Place};
use super::chatgpt::ChatGpt;
use super::codex::{self, Codex, CodexAccount, CodexError, CodexModel};
use super::gemini::{self, Gemini};
use super::http::{Failure, Http};
use super::ollama::{self, Ollama};
use super::openai::{self, can_chat, Flavor, OpenAi};
use super::remote::{Api, RemoteModel};
use super::responses::Responses;
use super::transcribe::RemoteStt;
use super::{Destination, ModelInfo};
use crate::brain::model::{Model, ModelError};
use crate::platform::{PlatformError, Secret, SecretStore};
use crate::settings::secrets::provider_key;
use crate::settings::{CloudProvider, CloudProviderKind as Kind, Settings};

const LM_STUDIO_URL: &str = "http://127.0.0.1:1234/v1";
const OLLAMA_CLOUD: &str = "Ollama Cloud";
const CHATGPT: &str = "your ChatGPT plan";

pub struct Connection {
    pub model: Box<dyn Model>,
    pub destination: Destination,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ConnectError {
    #[error("this provider is switched off")]
    Off,
    /// The request would leave this computer and the user has not allowed it.
    #[error("this model runs outside your computer, and cloud models are switched off")]
    CloudOff(Destination),
    #[error("choose a model first")]
    NoModel,
    #[error("add an API key first")]
    NoKey,
    #[error("sign in with ChatGPT first")]
    NotSignedIn,
    #[error("this one is reached through the Codex app, not an address")]
    ThroughCodex,
    #[error(transparent)]
    Codex(#[from] CodexError),
    #[error("this account cannot turn speech into text")]
    NoSpeech,
    #[error("the server address {0}")]
    Address(&'static str),
    #[error(transparent)]
    Model(#[from] ModelError),
    #[error("could not read the API key: {0}")]
    Keychain(PlatformError),
}

impl From<Failure> for ConnectError {
    fn from(f: Failure) -> Self {
        ConnectError::Model(f.error)
    }
}

/// The model chosen for planning, or `None` for Juvo's own.
pub fn connect_planner(
    settings: &Settings,
    secrets: &dyn SecretStore,
    chatgpt: &Arc<ChatGpt>,
) -> Result<Option<Connection>, ConnectError> {
    let Some(id) = &settings.models.planner else {
        return Ok(None);
    };
    // Never falls back quietly: the user decides where requests go.
    let provider = settings
        .cloud
        .providers
        .iter()
        .find(|p| p.id() == *id)
        .filter(|p| p.enabled)
        .ok_or(ConnectError::Off)?;
    if provider.kind == Kind::ChatGpt {
        return connect_chatgpt(provider, chatgpt, settings.cloud.enabled).map(Some);
    }
    if provider.kind == Kind::Codex {
        return connect_codex(provider, settings.cloud.enabled).map(Some);
    }
    let key = provider_key(secrets, provider).map_err(ConnectError::Keychain)?;
    connect(provider, key.as_ref(), settings.cloud.enabled).map(Some)
}

/// Connects to the provider's chosen model. Checks the key and the model
/// with one small request that holds nothing of the user's.
pub fn connect(
    provider: &CloudProvider,
    key: Option<&Secret>,
    allow_cloud: bool,
) -> Result<Connection, ConnectError> {
    let model = chosen_model(provider)?;
    let server = Server::new(provider, key, allow_cloud)?;
    let mut destination = server.destination.clone();
    let http = server.http;
    let (vision, api): (bool, Box<dyn Api>) = match provider.kind {
        Kind::Anthropic => {
            let info = http.get(&format!("/v1/models/{model}"))?;
            let can = |path: &str| info["capabilities"].pointer(path) == Some(&json!(true));
            (
                can("/image_input/supported"),
                Box::new(Anthropic {
                    model: model.into(),
                    has_effort: can("/effort/low/supported"),
                }),
            )
        }
        Kind::OpenAi => {
            http.get(&format!("/models/{model}"))?;
            (
                true,
                Box::new(OpenAi {
                    model: model.into(),
                    flavor: Flavor::OpenAi,
                }),
            )
        }
        Kind::Gemini => {
            let model = model.trim_start_matches("models/");
            http.get(&format!("/v1beta/models/{model}"))?;
            (
                model.starts_with("gemini"),
                Box::new(Gemini {
                    model: model.into(),
                }),
            )
        }
        // `Server::new` has already sent this one to `connect_chatgpt`.
        Kind::ChatGpt => return Err(ConnectError::NotSignedIn),
        Kind::Codex => return Err(ConnectError::ThroughCodex),
        Kind::Ollama => {
            let tags = http.get("/api/tags")?;
            let tag = find_tag(&tags, model).ok_or(ModelError::UnknownModel)?;
            if ollama::runs_in_cloud(tag) {
                destination = Destination::Cloud(OLLAMA_CLOUD.into());
                allowed(&destination, allow_cloud)?;
            }
            let info = http.post("/api/show", &json!({"model": model}))?;
            let vision = info["capabilities"]
                .as_array()
                .is_some_and(|c| c.iter().any(|x| x == "vision"));
            (
                vision,
                Box::new(Ollama {
                    model: model.into(),
                }),
            )
        }
        Kind::LmStudio | Kind::OpenAiCompatible => {
            let known = match server_models(provider.kind, &http, &destination) {
                Ok(models) => models,
                // Not every server can list its models.
                Err(f) if f.status == Some(404) => Vec::new(),
                Err(f) => return Err(f.into()),
            };
            let vision = known
                .iter()
                .find(|m| m.id == model)
                .and_then(|m| m.vision)
                .unwrap_or(false);
            let flavor = match destination {
                Destination::Cloud(_) => Flavor::Cloud,
                _ => Flavor::Local,
            };
            (
                vision,
                Box::new(OpenAi {
                    model: model.into(),
                    flavor,
                }),
            )
        }
    };
    Ok(Connection {
        model: Box::new(RemoteModel::new(
            model.to_owned(),
            vision && provider.send_screenshots,
            http,
            api,
        )),
        destination,
    })
}

/// Whether this provider can turn speech into text for Juvo: OpenAI with
/// an API key, and OpenRouter. The others either take no sound (Anthropic),
/// do not allow it for this kind of sign-in (the ChatGPT plan), or have
/// not been built yet.
pub fn can_transcribe(provider: &CloudProvider) -> bool {
    match provider.kind {
        Kind::OpenAi => provider.base_url.is_none(),
        Kind::OpenAiCompatible => provider.id() == super::openrouter::provider().id(),
        _ => false,
    }
}

/// Connects to a provider for speech-to-text. The user's voice then leaves
/// this computer, so it needs the cloud switch like everything else.
pub fn connect_speech(
    provider: &CloudProvider,
    key: Option<&Secret>,
    allow_cloud: bool,
) -> Result<RemoteStt, ConnectError> {
    if !can_transcribe(provider) {
        return Err(ConnectError::NoSpeech);
    }
    let server = Server::new(provider, key, allow_cloud)?;
    Ok(if provider.kind == Kind::OpenAi {
        RemoteStt::openai(server.http, &server.destination)
    } else {
        RemoteStt::openrouter(server.http, &server.destination)
    })
}

/// The models a provider offers, for the user to choose from.
pub fn list_models(
    provider: &CloudProvider,
    key: Option<&Secret>,
    allow_cloud: bool,
) -> Result<Vec<ModelInfo>, ConnectError> {
    let server = Server::new(provider, key, allow_cloud)?;
    Ok(server_models(
        provider.kind,
        &server.http,
        &server.destination,
    )?)
}

/// Connects to a model the user's ChatGPT plan pays for.
pub fn connect_chatgpt(
    provider: &CloudProvider,
    chatgpt: &Arc<ChatGpt>,
    allow_cloud: bool,
) -> Result<Connection, ConnectError> {
    let model = chosen_model(provider)?;
    let server = plan_server(provider, chatgpt, allow_cloud)?;
    let offered = server_models(Kind::ChatGpt, &server.http, &server.destination)?;
    if !offered.iter().any(|m| m.id == model) {
        return Err(ModelError::UnknownModel.into());
    }
    Ok(Connection {
        model: Box::new(RemoteModel::new(
            model.to_owned(),
            provider.send_screenshots,
            server.http,
            Box::new(Responses {
                model: model.into(),
            }),
        )),
        destination: server.destination,
    })
}

/// Plans through the Codex app on this computer, signed in with the user's
/// ChatGPT plan. Codex is started here to check the sign-in and the model,
/// and that same Codex then plans.
pub fn connect_codex(
    provider: &CloudProvider,
    allow_cloud: bool,
) -> Result<Connection, ConnectError> {
    let destination = Destination::Cloud(codex::LABEL.into());
    allowed(&destination, allow_cloud)?;
    let model = chosen_model(provider)?;
    let path = codex::find_codex().ok_or(CodexError::NotInstalled)?;
    let running = Codex::start(&path)?;
    if running.account()? == CodexAccount::SignedOut {
        return Err(ModelError::SignedOut.into());
    }
    let offered = running.models()?;
    let info = offered
        .iter()
        .find(|m| m.id == model)
        .ok_or(ModelError::UnknownModel)?;
    let vision = info.vision && provider.send_screenshots;
    Ok(Connection {
        model: Box::new(CodexModel::running(running, path, model.to_owned(), vision)),
        destination,
    })
}

/// The models Codex offers to the account it is signed in with.
pub fn list_codex_models(allow_cloud: bool) -> Result<Vec<ModelInfo>, ConnectError> {
    let destination = Destination::Cloud(codex::LABEL.into());
    allowed(&destination, allow_cloud)?;
    let path = codex::find_codex().ok_or(CodexError::NotInstalled)?;
    let running = Codex::start(&path)?;
    if running.account()? == CodexAccount::SignedOut {
        return Err(ModelError::SignedOut.into());
    }
    Ok(running
        .models()?
        .into_iter()
        .map(|m| ModelInfo {
            id: m.id,
            name: m.name,
            vision: Some(m.vision),
            destination: destination.clone(),
        })
        .collect())
}

/// The models the signed-in plan includes, best first as OpenAI orders them.
pub fn list_chatgpt_models(
    provider: &CloudProvider,
    chatgpt: &Arc<ChatGpt>,
    allow_cloud: bool,
) -> Result<Vec<ModelInfo>, ConnectError> {
    let server = plan_server(provider, chatgpt, allow_cloud)?;
    Ok(server_models(
        Kind::ChatGpt,
        &server.http,
        &server.destination,
    )?)
}

fn plan_server(
    provider: &CloudProvider,
    chatgpt: &Arc<ChatGpt>,
    allow_cloud: bool,
) -> Result<Server, ConnectError> {
    let destination = Destination::Cloud(CHATGPT.into());
    allowed(&destination, allow_cloud)?;
    if provider.base_url.is_some() {
        // The sign-in must never reach another server.
        return Err(ConnectError::Address("cannot be changed for ChatGPT"));
    }
    let account = chatgpt.account().map_err(ConnectError::Keychain)?;
    if !account.is_some_and(|a| a.signed_in) {
        return Err(ConnectError::NotSignedIn);
    }
    let base = BaseUrl::parse(chatgpt.api_url()).map_err(ConnectError::Address)?;
    Ok(Server {
        http: Http::new(base, Vec::new()).with_bearer(chatgpt.clone()),
        destination,
    })
}

fn chosen_model(provider: &CloudProvider) -> Result<&str, ConnectError> {
    let model = provider
        .model
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .ok_or(ConnectError::NoModel)?;
    if is_model_id(model) {
        Ok(model)
    } else {
        Err(ModelError::UnknownModel.into())
    }
}

/// A server Juvo may talk to. Building one is what checks that.
struct Server {
    http: Http,
    destination: Destination,
}

impl Server {
    fn new(
        provider: &CloudProvider,
        key: Option<&Secret>,
        allow_cloud: bool,
    ) -> Result<Self, ConnectError> {
        let (default, name, needs_key) = match provider.kind {
            Kind::ChatGpt => return Err(ConnectError::NotSignedIn),
            Kind::Codex => return Err(ConnectError::ThroughCodex),
            Kind::Anthropic => (Some(anthropic::URL), "Anthropic", true),
            Kind::OpenAi => (Some(openai::URL), "OpenAI", true),
            Kind::Gemini => (Some(gemini::URL), "Google Gemini", true),
            Kind::Ollama => (Some(ollama::URL), "Ollama", false),
            Kind::LmStudio => (Some(LM_STUDIO_URL), "LM Studio", false),
            Kind::OpenAiCompatible => (None, "Local server", false),
        };
        let url = provider
            .base_url
            .as_deref()
            .or(default)
            .ok_or(ConnectError::Address("is missing"))?;
        let base = BaseUrl::parse(url).map_err(ConnectError::Address)?;
        let destination = match base.place() {
            Place::ThisComputer => Destination::LocalServer(name.into()),
            Place::LocalNetwork => Destination::Network(base.host().to_owned()),
            // A custom address is shown as it is, not under a trusted name.
            Place::Internet if provider.base_url.is_some() => {
                Destination::Cloud(base.host().to_owned())
            }
            Place::Internet => Destination::Cloud(name.into()),
        };
        allowed(&destination, allow_cloud)?;
        let key = key.map(|k| k.expose().trim()).filter(|k| !k.is_empty());
        if needs_key && key.is_none() {
            return Err(ConnectError::NoKey);
        }
        let mut headers = Vec::new();
        match (provider.kind, key) {
            (Kind::Anthropic, Some(k)) => {
                headers.push(("x-api-key", k.to_owned()));
                headers.push(("anthropic-version", anthropic::VERSION.into()));
                if provider
                    .model
                    .as_deref()
                    .is_some_and(anthropic::has_fallback)
                {
                    headers.push(("anthropic-beta", anthropic::FALLBACK_BETA.into()));
                }
            }
            (Kind::Gemini, Some(k)) => headers.push(("x-goog-api-key", k.to_owned())),
            (_, Some(k)) => headers.push(("authorization", format!("Bearer {k}"))),
            (_, None) => {}
        }
        Ok(Self {
            http: Http::new(base, headers),
            destination,
        })
    }
}

fn allowed(destination: &Destination, allow_cloud: bool) -> Result<(), ConnectError> {
    if destination.leaves_device() && !allow_cloud {
        Err(ConnectError::CloudOff(destination.clone()))
    } else {
        Ok(())
    }
}

/// Model names go into paths and labels, so only the usual characters pass.
fn is_model_id(id: &str) -> bool {
    id.len() <= 256
        && !id.contains("..")
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:/@".contains(&b))
}

/// Ollama adds ":latest" to names without a tag.
fn find_tag<'a>(tags: &'a Value, model: &str) -> Option<&'a Value> {
    let full = format!("{model}:latest");
    tags["models"]
        .as_array()?
        .iter()
        .find(|t| t["name"].as_str().is_some_and(|n| n == model || n == full))
}

pub(super) fn server_models(
    kind: Kind,
    http: &Http,
    destination: &Destination,
) -> Result<Vec<ModelInfo>, Failure> {
    let info = |id: &str, name: &str, vision: Option<bool>| ModelInfo {
        id: id.to_owned(),
        name: name.to_owned(),
        vision,
        destination: destination.clone(),
    };
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let array = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let mut models: Vec<ModelInfo> = match kind {
        Kind::Anthropic => array(&http.get("/v1/models?limit=1000")?["data"])
            .iter()
            .map(|m| {
                info(
                    &text(&m["id"]),
                    &text(&m["display_name"]),
                    m["capabilities"]["image_input"]["supported"].as_bool(),
                )
            })
            .collect(),
        // Codex lists its models itself (`list_codex_models`); it has no address.
        Kind::Codex => Vec::new(),
        Kind::ChatGpt => array(&http.get("/models")?["models"])
            .iter()
            .filter(|m| m["visibility"] == "list")
            .map(|m| info(&text(&m["slug"]), &text(&m["display_name"]), None))
            .collect(),
        Kind::Gemini => array(&http.get("/v1beta/models?pageSize=1000")?["models"])
            .iter()
            .filter(|m| {
                array(&m["supportedGenerationMethods"])
                    .iter()
                    .any(|x| x == "generateContent")
            })
            .map(|m| {
                let id = text(&m["name"]).trim_start_matches("models/").to_owned();
                let vision = id.starts_with("gemini").then_some(true);
                info(&id, &text(&m["displayName"]), vision)
            })
            .collect(),
        Kind::Ollama => array(&http.get("/api/tags")?["models"])
            .iter()
            .map(|m| {
                let name = text(&m["name"]);
                let mut i = info(&name, &name, None);
                if ollama::runs_in_cloud(m) {
                    i.destination = Destination::Cloud(OLLAMA_CLOUD.into());
                }
                i
            })
            .collect(),
        Kind::LmStudio => {
            let root = http.at(http.base().without("/v1"));
            match root.get("/api/v1/models") {
                Ok(list) => array(&list["models"])
                    .iter()
                    .filter(|m| m["type"] == "llm")
                    .map(|m| {
                        info(
                            &text(&m["key"]),
                            &text(&m["display_name"]),
                            m["capabilities"]["vision"].as_bool(),
                        )
                    })
                    .collect(),
                // Versions before 0.4 only have the older list.
                Err(f) if f.status == Some(404) => array(&root.get("/api/v0/models")?["data"])
                    .iter()
                    .filter(|m| m["type"] == "llm" || m["type"] == "vlm")
                    .map(|m| {
                        let id = text(&m["id"]);
                        info(&id, &id, Some(m["type"] == "vlm"))
                    })
                    .collect(),
                Err(f) => return Err(f),
            }
        }
        Kind::OpenAi | Kind::OpenAiCompatible => array(&http.get("/models")?["data"])
            .iter()
            .map(|m| {
                let id = text(&m["id"]);
                // llama.cpp says what a model can read; most servers do not.
                let vision = m["architecture"]["input_modalities"]
                    .as_array()
                    .map(|i| i.iter().any(|x| x == "image"));
                info(&id, &id, vision)
            })
            .collect(),
    };
    models.retain(|m| !m.id.is_empty() && can_chat(&m.id));
    for m in &mut models {
        if m.name.is_empty() {
            m.name.clone_from(&m.id);
        }
    }
    Ok(models)
}

#[cfg(test)]
mod tests;
