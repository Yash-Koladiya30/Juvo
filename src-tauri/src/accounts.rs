//! The user's other models as the planner: their ChatGPT plan, an API key
//! for Anthropic, OpenAI or Gemini, or an AI program already running on
//! this computer. Nothing here is on until the user chooses it. Keys go
//! straight to the keychain and are never returned to the window.

use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use juvo_core::platform::keychain::KeychainSecretStore;
use juvo_core::platform::{Secret, SecretStore};
use juvo_core::providers::chatgpt::ChatGpt;
use juvo_core::providers::discover::{find_local_servers, Found};
use juvo_core::providers::{list_chatgpt_models, list_models};
use juvo_core::settings::secrets::{provider_key, set_provider_key};
use juvo_core::settings::{CloudProvider, CloudProviderKind as Kind, Settings, SettingsStore};
use juvo_core::stop::StopToken;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

const EVENT: &str = "accounts";
/// The services Juvo knows by name. Each is reached at its usual address.
const SERVICES: [Kind; 4] = [Kind::ChatGpt, Kind::Anthropic, Kind::OpenAi, Kind::Gemini];

/// Kept for the life of the app. There is one `ChatGpt` only: its tokens
/// change at every renewal, and two copies would cancel each other's.
pub struct Accounts {
    pub secrets: Arc<dyn SecretStore>,
    pub chatgpt: Arc<ChatGpt>,
    /// The running sign-in, so it can be cancelled.
    signing_in: Mutex<Option<StopToken>>,
    /// AI programs found on this computer by the last search.
    found: Mutex<Vec<Found>>,
}

impl Default for Accounts {
    fn default() -> Self {
        let secrets: Arc<dyn SecretStore> = Arc::new(KeychainSecretStore::default());
        Self {
            chatgpt: Arc::new(ChatGpt::new(secrets.clone())),
            secrets,
            signing_in: Mutex::new(None),
            found: Mutex::new(Vec::new()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AccountRow {
    /// Names the provider in every other command.
    id: String,
    kind: Kind,
    /// For programs found on this computer: what they are called.
    name: Option<String>,
    /// Signed in, or a key is stored, or the program is running.
    connected: bool,
    email: Option<String>,
    model: Option<String>,
    send_screenshots: bool,
    /// Requests to it leave this computer.
    cloud: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AccountsStatus {
    /// The provider that plans, or `None` for Juvo's own model.
    using: Option<String>,
    accounts: Vec<AccountRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Update {
    SignedIn,
    SignInFailed { problem: String },
}

fn usual(kind: Kind) -> CloudProvider {
    CloudProvider {
        kind,
        enabled: false,
        base_url: None,
        model: None,
        send_screenshots: true,
    }
}

fn store(app: &AppHandle) -> Result<SettingsStore, String> {
    app.path()
        .app_config_dir()
        .map(SettingsStore::new)
        .map_err(|_| "The settings folder was not found.".to_owned())
}

pub fn load_settings(app: &AppHandle) -> Settings {
    store(app)
        .ok()
        .and_then(|s| s.load().ok())
        .map(|l| l.settings)
        .unwrap_or_default()
}

fn is_service(kind: Kind) -> bool {
    SERVICES.contains(&kind)
}

/// The provider called `id`: from the settings, else one of the known
/// services, else a program the last search found.
fn provider(settings: &Settings, found: &[Found], id: &str) -> Option<CloudProvider> {
    settings
        .cloud
        .providers
        .iter()
        .find(|p| p.id() == id)
        .cloned()
        .or_else(|| SERVICES.into_iter().map(usual).find(|p| p.id() == id))
        .or_else(|| {
            found
                .iter()
                .map(|f| f.provider.clone())
                .find(|p| p.id() == id)
        })
}

/// Makes `chosen` with `model` the planner. Only a known service switches
/// on the cloud: a program on this computer does not need it, and one that
/// passes requests on is refused when it is used, with the reason.
fn choose(settings: &mut Settings, mut chosen: CloudProvider, model: String) {
    let id = chosen.id();
    chosen.enabled = true;
    chosen.model = Some(model);
    if is_service(chosen.kind) {
        settings.cloud.enabled = true;
    }
    match settings.cloud.providers.iter_mut().find(|p| p.id() == id) {
        Some(existing) => *existing = chosen,
        None => settings.cloud.providers.push(chosen),
    }
    settings.models.planner = Some(id);
}

fn rows(settings: &Settings, accounts: &Accounts) -> Vec<AccountRow> {
    let saved = |p: &CloudProvider| {
        settings
            .cloud
            .providers
            .iter()
            .find(|s| s.id() == p.id())
            .cloned()
    };
    let chatgpt = accounts.chatgpt.account().ok().flatten();
    let mut out: Vec<AccountRow> = SERVICES
        .into_iter()
        .map(|kind| {
            let p = saved(&usual(kind)).unwrap_or_else(|| usual(kind));
            let (connected, email) = if kind == Kind::ChatGpt {
                let account = chatgpt.as_ref().filter(|a| a.signed_in);
                (account.is_some(), account.and_then(|a| a.email.clone()))
            } else {
                let key = provider_key(accounts.secrets.as_ref(), &p).ok().flatten();
                (key.is_some(), None)
            };
            AccountRow {
                id: p.id(),
                kind,
                name: None,
                connected,
                email,
                model: p.model,
                send_screenshots: p.send_screenshots,
                cloud: true,
            }
        })
        .collect();
    let found = accounts.found.lock().unwrap_or_else(|e| e.into_inner());
    for f in found.iter() {
        let p = saved(&f.provider).unwrap_or_else(|| f.provider.clone());
        out.push(AccountRow {
            id: p.id(),
            kind: p.kind,
            name: Some(f.name.clone()),
            connected: !f.needs_key,
            email: None,
            model: p.model,
            send_screenshots: p.send_screenshots,
            cloud: false,
        });
    }
    // A program chosen earlier that is not running now is still listed.
    for p in &settings.cloud.providers {
        if !out.iter().any(|r| r.id == p.id()) {
            out.push(AccountRow {
                id: p.id(),
                kind: p.kind,
                name: None,
                connected: false,
                email: None,
                model: p.model.clone(),
                send_screenshots: p.send_screenshots,
                cloud: false,
            });
        }
    }
    out
}

fn status(app: &AppHandle, accounts: &Accounts) -> AccountsStatus {
    let settings = load_settings(app);
    let using = settings.models.planner.clone().filter(|id| {
        settings
            .cloud
            .providers
            .iter()
            .any(|p| p.id() == *id && p.enabled)
    });
    AccountsStatus {
        using,
        accounts: rows(&settings, accounts),
    }
}

#[tauri::command]
pub fn accounts_status(app: AppHandle, accounts: State<'_, Accounts>) -> AccountsStatus {
    status(&app, &accounts)
}

/// Looks for AI programs running on this computer (Ollama, LM Studio, …).
#[tauri::command]
pub async fn accounts_find(app: AppHandle) -> Result<AccountsStatus, String> {
    let found = find_local_servers();
    let accounts = app.state::<Accounts>();
    *accounts.found.lock().unwrap_or_else(|e| e.into_inner()) = found;
    Ok(status(&app, &accounts))
}

/// Opens an address in the user's browser.
fn open_in_browser(url: &str) {
    let mut command = if cfg!(target_os = "windows") {
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        Command::new("/usr/bin/open")
    };
    let _ = command.arg(url).status();
}

/// "Sign in with ChatGPT": the user approves Juvo on OpenAI's page in
/// their own browser. The result arrives as an `accounts` event.
#[tauri::command]
pub fn accounts_sign_in(app: AppHandle, accounts: State<'_, Accounts>) -> Result<(), String> {
    let mut running = accounts
        .signing_in
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(earlier) = running.take() {
        earlier.stop();
    }
    let stop = StopToken::new();
    *running = Some(stop.clone());
    let chatgpt = accounts.chatgpt.clone();
    std::thread::Builder::new()
        .name("juvo-chatgpt-sign-in".into())
        .spawn(move || {
            let result = chatgpt.begin_sign_in(false).and_then(|pending| {
                open_in_browser(pending.url());
                pending.finish(&stop, Duration::from_secs(300))
            });
            let update = match result {
                Ok(_) => Update::SignedIn,
                Err(e) => Update::SignInFailed {
                    problem: format!("Sign-in did not finish: {e}."),
                },
            };
            let _ = app.emit(EVENT, update);
        })
        .map_err(|_| "The sign-in could not start.".to_owned())?;
    Ok(())
}

/// Signs out of ChatGPT here and at OpenAI, and goes back to Juvo's own
/// model if the plan was the planner.
#[tauri::command]
pub fn accounts_sign_out(
    app: AppHandle,
    accounts: State<'_, Accounts>,
) -> Result<AccountsStatus, String> {
    if let Some(running) = accounts
        .signing_in
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
    {
        running.stop();
    }
    accounts.chatgpt.sign_out().map_err(|e| e.to_string())?;
    let mut settings = load_settings(&app);
    if settings.models.planner.as_deref() == Some(usual(Kind::ChatGpt).id().as_str()) {
        settings.models.planner = None;
        store(&app)?
            .save(&settings)
            .map_err(|_| "The settings could not be saved.")?;
    }
    Ok(status(&app, &accounts))
}

/// Checks an API key with the service it is for and, if it works, stores
/// it in the keychain. An empty key removes the stored one. Returns the
/// models the key can use.
#[tauri::command]
pub async fn accounts_set_key(
    app: AppHandle,
    id: String,
    key: String,
) -> Result<Vec<String>, String> {
    let accounts = app.state::<Accounts>();
    let mut settings = load_settings(&app);
    let found = accounts
        .found
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let p = provider(&settings, &found, &id).ok_or("No such provider.")?;
    if p.kind == Kind::ChatGpt {
        return Err("ChatGPT uses sign-in, not a key.".into());
    }
    let key = Secret::new(key.trim().to_owned());
    if key.expose().is_empty() {
        set_provider_key(accounts.secrets.as_ref(), &p, &key).map_err(|e| e.to_string())?;
        if settings.models.planner.as_deref() == Some(id.as_str()) {
            settings.models.planner = None;
            store(&app)?
                .save(&settings)
                .map_err(|_| "The settings could not be saved.")?;
        }
        return Ok(Vec::new());
    }
    // Entering a key for a service is the permission to ask that service.
    let models =
        list_models(&p, Some(&key), true).map_err(|e| format!("That key did not work: {e}."))?;
    set_provider_key(accounts.secrets.as_ref(), &p, &key).map_err(|e| e.to_string())?;
    Ok(models.into_iter().map(|m| m.id).collect())
}

/// The models a connected provider offers.
#[tauri::command]
pub async fn accounts_models(app: AppHandle, id: String) -> Result<Vec<String>, String> {
    let accounts = app.state::<Accounts>();
    let settings = load_settings(&app);
    let found = accounts
        .found
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let p = provider(&settings, &found, &id).ok_or("No such provider.")?;
    let models = if p.kind == Kind::ChatGpt {
        list_chatgpt_models(&p, &accounts.chatgpt, true)
    } else {
        let key = provider_key(accounts.secrets.as_ref(), &p).map_err(|e| e.to_string())?;
        list_models(&p, key.as_ref(), true)
    };
    let models = models.map_err(|e| format!("The models could not be listed: {e}."))?;
    Ok(models.into_iter().map(|m| m.id).collect())
}

/// Chooses who plans: a provider and one of its models, or `None` for
/// Juvo's own model on this computer. Used from the next request on.
#[tauri::command]
pub fn accounts_use(
    app: AppHandle,
    accounts: State<'_, Accounts>,
    id: Option<String>,
    model: Option<String>,
) -> Result<AccountsStatus, String> {
    let mut settings = load_settings(&app);
    match id {
        None => settings.models.planner = None,
        Some(id) => {
            let found = accounts
                .found
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let p = provider(&settings, &found, &id).ok_or("No such provider.")?;
            let model = model
                .filter(|m| !m.trim().is_empty())
                .ok_or("Choose a model first.")?;
            choose(&mut settings, p, model);
        }
    }
    store(&app)?
        .save(&settings)
        .map_err(|_| "The settings could not be saved.")?;
    Ok(status(&app, &accounts))
}

/// "Never send screenshots": only element lists and text go to a provider.
#[tauri::command]
pub fn accounts_set_screenshots(
    app: AppHandle,
    accounts: State<'_, Accounts>,
    id: String,
    send: bool,
) -> Result<AccountsStatus, String> {
    let mut settings = load_settings(&app);
    let found = accounts
        .found
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let mut p = provider(&settings, &found, &id).ok_or("No such provider.")?;
    p.send_screenshots = send;
    match settings.cloud.providers.iter_mut().find(|s| s.id() == id) {
        Some(existing) => existing.send_screenshots = send,
        None => settings.cloud.providers.push(p),
    }
    store(&app)?
        .save(&settings)
        .map_err(|_| "The settings could not be saved.")?;
    Ok(status(&app, &accounts))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local() -> CloudProvider {
        CloudProvider {
            kind: Kind::Ollama,
            ..usual(Kind::Ollama)
        }
    }

    #[test]
    fn choosing_a_service_switches_the_cloud_on_and_makes_it_the_planner() {
        let mut s = Settings::default();
        assert!(!s.cloud.enabled);
        choose(&mut s, usual(Kind::Anthropic), "some-model".into());
        assert!(s.cloud.enabled);
        assert_eq!(s.models.planner.as_deref(), Some("anthropic"));
        let p = &s.cloud.providers[0];
        assert!(p.enabled);
        assert_eq!(p.model.as_deref(), Some("some-model"));
        assert!(s.validate().is_empty());
        // Choosing again changes the model and adds nothing.
        choose(&mut s, usual(Kind::Anthropic), "other".into());
        assert_eq!(s.cloud.providers.len(), 1);
        assert_eq!(s.cloud.providers[0].model.as_deref(), Some("other"));
    }

    #[test]
    fn choosing_a_program_on_this_computer_leaves_the_cloud_off() {
        let mut s = Settings::default();
        choose(&mut s, local(), "llava".into());
        assert!(!s.cloud.enabled);
        assert_eq!(s.models.planner.as_deref(), Some("ollama"));
        assert!(s.validate().is_empty());
    }

    #[test]
    fn providers_are_found_by_id_and_unknown_ones_are_not() {
        let s = Settings::default();
        assert_eq!(
            provider(&s, &[], "chatgpt").map(|p| p.kind),
            Some(Kind::ChatGpt)
        );
        assert_eq!(
            provider(&s, &[], "gemini").map(|p| p.kind),
            Some(Kind::Gemini)
        );
        assert!(provider(&s, &[], "ollama").is_none());
        let found = vec![Found {
            name: "Ollama".into(),
            provider: local(),
            models: vec![],
            needs_key: false,
        }];
        assert_eq!(
            provider(&s, &found, "ollama").map(|p| p.kind),
            Some(Kind::Ollama)
        );
        assert!(provider(&s, &found, "elsewhere").is_none());
    }

    #[test]
    fn updates_have_stable_shapes() {
        assert_eq!(
            serde_json::to_string(&Update::SignedIn).unwrap(),
            r#"{"state":"signed_in"}"#
        );
        assert_eq!(
            serde_json::to_string(&Update::SignInFailed {
                problem: "p".into()
            })
            .unwrap(),
            r#"{"state":"sign_in_failed","problem":"p"}"#
        );
    }
}
