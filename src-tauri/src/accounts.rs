//! The user's other models as the planner: their ChatGPT plan, an API key
//! for Anthropic, OpenAI or Gemini, or an AI program already running on
//! this computer. Nothing here is on until the user chooses it. Keys go
//! straight to the keychain and are never returned to the window.

use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use juvo_core::platform::keychain::KeychainSecretStore;
use juvo_core::platform::{OsSpeech, Secret, SecretStore};
use juvo_core::providers::chatgpt::{Account as ChatGptAccount, ChatGpt};
use juvo_core::providers::codex::{self, Codex, CodexAccount};
use juvo_core::providers::discover::{find_local_servers, Found};
use juvo_core::providers::openrouter;
use juvo_core::providers::{can_transcribe, list_chatgpt_models, list_codex_models, list_models};
use juvo_core::settings::secrets::{has_provider_key, provider_key, set_provider_key};
use juvo_core::settings::{
    CloudProvider, CloudProviderKind as Kind, Settings, SettingsStore, SpeechLanguage,
    SYSTEM_SPEECH,
};
use juvo_core::stop::StopToken;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

const EVENT: &str = "accounts";
const OPENROUTER: &str = "OpenRouter";

/// The services Juvo knows by name, each at its own fixed address.
fn services() -> Vec<CloudProvider> {
    let mut all: Vec<CloudProvider> = [
        Kind::ChatGpt,
        Kind::Codex,
        Kind::Anthropic,
        Kind::OpenAi,
        Kind::Gemini,
    ]
    .into_iter()
    .map(usual)
    .collect();
    all.push(openrouter::provider());
    all.push(deepseek());
    all
}

/// DeepSeek speaks OpenAI's chat format at its own address.
fn deepseek() -> CloudProvider {
    CloudProvider {
        kind: Kind::OpenAiCompatible,
        base_url: Some("https://api.deepseek.com".into()),
        ..usual(Kind::OpenAiCompatible)
    }
}

/// The name of a known service that is reached as "any server".
fn service_name(p: &CloudProvider) -> Option<&'static str> {
    if is_openrouter(p) {
        Some(OPENROUTER)
    } else if p.id() == deepseek().id() {
        Some("DeepSeek")
    } else {
        None
    }
}

/// Kept for the life of the app. There is one `ChatGpt` only: its tokens
/// change at every renewal, and two copies would cancel each other's.
pub struct Accounts {
    pub secrets: Arc<dyn SecretStore>,
    pub chatgpt: Arc<ChatGpt>,
    /// The running sign-in, so it can be cancelled.
    signing_in: Mutex<Option<StopToken>>,
    /// AI programs found on this computer by the last search.
    found: Mutex<Vec<Found>>,
    /// A Codex kept running to say whether it is signed in, so Setup does
    /// not start a new one each time it looks.
    codex: Mutex<Option<Codex>>,
}

impl Default for Accounts {
    fn default() -> Self {
        let secrets: Arc<dyn SecretStore> = Arc::new(KeychainSecretStore::default());
        Self {
            chatgpt: Arc::new(ChatGpt::new(secrets.clone())),
            secrets,
            signing_in: Mutex::new(None),
            found: Mutex::new(Vec::new()),
            codex: Mutex::new(None),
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
    /// Connected by signing in on the service's page, not by typing a key.
    sign_in: bool,
    /// It can also turn speech into text.
    speech: bool,
    /// The program it needs (Codex) is not on this computer.
    missing: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AccountsStatus {
    /// The provider that plans, or `None` for Juvo's own model.
    using: Option<String>,
    /// The provider that turns speech into text, `"system"` for the
    /// computer's own recogniser, or `None` for Juvo's model on this
    /// computer.
    voice: Option<String>,
    /// The user's languages the computer's own recogniser knows without the
    /// network. Empty where there is none Juvo can use (Windows).
    system_speech: Vec<SpeechLanguage>,
    /// Results and questions are also said out loud.
    speaks: bool,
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

fn is_service(p: &CloudProvider) -> bool {
    services().iter().any(|s| s.id() == p.id())
}

fn is_openrouter(p: &CloudProvider) -> bool {
    p.id() == openrouter::provider().id()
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
        .or_else(|| services().into_iter().find(|p| p.id() == id))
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
///
/// A service that can also hear becomes the voice too, unless the user
/// already has a speech model on this computer or chose a voice before:
/// that way nothing has to be downloaded to start talking.
fn choose(settings: &mut Settings, mut chosen: CloudProvider, model: String, own_speech: bool) {
    let id = chosen.id();
    if can_transcribe(&chosen) && !own_speech && settings.models.speech.is_none() {
        settings.models.speech = Some(id.clone());
    }
    chosen.enabled = true;
    chosen.model = Some(model);
    if is_service(&chosen) {
        settings.cloud.enabled = true;
    }
    match settings.cloud.providers.iter_mut().find(|p| p.id() == id) {
        Some(existing) => *existing = chosen,
        None => settings.cloud.providers.push(chosen),
    }
    settings.models.planner = Some(id);
}

/// Who Codex is signed in as, asked of the Codex kept running for this. A
/// Codex that stopped is started again next time.
fn codex_account(accounts: &Accounts, path: &std::path::Path) -> CodexAccount {
    let mut slot = accounts.codex.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_none() {
        *slot = Codex::start(path).ok();
    }
    match slot.as_ref().map(Codex::account) {
        Some(Ok(account)) => account,
        _ => {
            *slot = None;
            CodexAccount::SignedOut
        }
    }
}

fn rows(
    settings: &Settings,
    accounts: &Accounts,
    chatgpt: Option<ChatGptAccount>,
) -> Vec<AccountRow> {
    let saved = |p: &CloudProvider| {
        settings
            .cloud
            .providers
            .iter()
            .find(|s| s.id() == p.id())
            .cloned()
    };
    // Codex is asked only when it is on this computer.
    let codex_account = codex::find_codex().map(|path| codex_account(accounts, &path));
    let mut out: Vec<AccountRow> = services()
        .into_iter()
        .map(|service| {
            let p = saved(&service).unwrap_or(service);
            let (connected, email) = if p.kind == Kind::ChatGpt {
                let account = chatgpt.as_ref().filter(|a| a.signed_in);
                (account.is_some(), account.and_then(|a| a.email.clone()))
            } else if p.kind == Kind::Codex {
                match &codex_account {
                    Some(CodexAccount::ChatGpt { email, .. }) => (true, email.clone()),
                    Some(CodexAccount::ApiKey) => (true, None),
                    _ => (false, None),
                }
            } else {
                // Only whether a key is stored: reading it would make macOS ask.
                let stored = has_provider_key(accounts.secrets.as_ref(), &p).unwrap_or(false);
                (stored, None)
            };
            AccountRow {
                id: p.id(),
                kind: p.kind,
                name: service_name(&p).map(str::to_owned),
                connected,
                email,
                sign_in: p.kind == Kind::ChatGpt || p.kind == Kind::Codex || is_openrouter(&p),
                speech: connected && can_transcribe(&p),
                missing: p.kind == Kind::Codex && codex_account.is_none(),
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
            sign_in: false,
            speech: false,
            missing: false,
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
                sign_in: false,
                speech: false,
                missing: false,
            });
        }
    }
    out
}

/// What the account list shows for ChatGPT, without reading the keychain
/// (each read can make macOS ask for the user's password). Once the
/// keychain was read or a sign-in finished this run, that answer is used
/// and remembered in a plain file; before that, the remembered one. The
/// file holds only whether the user is signed in and their email, never a
/// token.
fn chatgpt_account(app: &AppHandle, accounts: &Accounts) -> Option<ChatGptAccount> {
    let path = app
        .path()
        .app_data_dir()
        .ok()
        .map(|d| d.join(CHATGPT_HINT_FILE));
    match accounts.chatgpt.known_account() {
        Some(known) => {
            if let Some(path) = &path {
                let hint = ChatGptHint::from(known.as_ref());
                if let Ok(text) = serde_json::to_string(&hint) {
                    let _ = std::fs::write(path, text);
                }
            }
            known
        }
        None => path
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|text| serde_json::from_str::<ChatGptHint>(&text).ok())
            .and_then(ChatGptHint::account),
    }
}

const CHATGPT_HINT_FILE: &str = "chatgpt-account.json";

/// See [`chatgpt_account`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, serde::Deserialize)]
struct ChatGptHint {
    known: bool,
    signed_in: bool,
    email: Option<String>,
}

impl From<Option<&ChatGptAccount>> for ChatGptHint {
    fn from(account: Option<&ChatGptAccount>) -> Self {
        account.map_or_else(Self::default, |a| Self {
            known: true,
            signed_in: a.signed_in,
            email: a.email.clone(),
        })
    }
}

impl ChatGptHint {
    fn account(self) -> Option<ChatGptAccount> {
        self.known.then_some(ChatGptAccount {
            email: self.email,
            signed_in: self.signed_in,
        })
    }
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
    let voice = settings.models.speech.clone();
    AccountsStatus {
        using,
        voice,
        system_speech: OsSpeech::new().languages(&settings.general.speech_languages),
        speaks: settings.voice.tts_enabled,
        accounts: rows(&settings, accounts, chatgpt_account(app, accounts)),
    }
}

/// Async, so it runs off the main thread: reading the keychain can wait on
/// macOS asking the user for their password, and the window must stay alive
/// meanwhile.
#[tauri::command]
pub async fn accounts_status(app: AppHandle) -> Result<AccountsStatus, String> {
    let accounts = app.state::<Accounts>();
    Ok(status(&app, &accounts))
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

/// Signing in on a service's own page in the user's browser: "Sign in
/// with ChatGPT" (the user's plan pays), or OpenRouter (which hands back a
/// key on the user's account, kept in the keychain). The result arrives as
/// an `accounts` event.
#[tauri::command]
pub fn accounts_sign_in(
    app: AppHandle,
    accounts: State<'_, Accounts>,
    id: String,
) -> Result<(), String> {
    let to_openrouter = id == openrouter::provider().id();
    let to_codex = id == usual(Kind::Codex).id();
    if !to_openrouter && !to_codex && id != usual(Kind::ChatGpt).id() {
        return Err("This one has no sign-in; it needs an API key.".into());
    }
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
    let secrets = accounts.secrets.clone();
    let wait = Duration::from_secs(300);
    std::thread::Builder::new()
        .name("juvo-sign-in".into())
        .spawn(move || {
            let result: Result<(), String> = if to_codex {
                // Codex runs its own sign-in and keeps the tokens; Juvo only
                // opens the page it gives.
                codex_sign_in(&stop, wait).map_err(|e| e.to_string())
            } else if to_openrouter {
                openrouter::begin_sign_in()
                    .and_then(|pending| {
                        open_in_browser(pending.url());
                        let key = pending.finish(&stop, wait)?;
                        set_provider_key(secrets.as_ref(), &openrouter::provider(), &key)?;
                        Ok(())
                    })
                    .map_err(|e| e.to_string())
            } else {
                chatgpt
                    .begin_sign_in(false)
                    .and_then(|pending| {
                        open_in_browser(pending.url());
                        pending.finish(&stop, wait).map(|_| ())
                    })
                    .map_err(|e| e.to_string())
            };
            if to_codex {
                // Ask a fresh Codex next time: the kept one may not know yet.
                let accounts = app.state::<Accounts>();
                *accounts.codex.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
            let update = match result {
                Ok(()) => Update::SignedIn,
                Err(e) => Update::SignInFailed {
                    problem: format!("Sign-in did not finish: {e}."),
                },
            };
            let _ = app.emit(EVENT, update);
        })
        .map_err(|_| "The sign-in could not start.".to_owned())?;
    Ok(())
}

fn codex_sign_in(stop: &StopToken, wait: Duration) -> Result<(), codex::CodexError> {
    let path = codex::find_codex().ok_or(codex::CodexError::NotInstalled)?;
    let running = Codex::start(&path)?;
    let sign_in = running.begin_sign_in()?;
    open_in_browser(&sign_in.url);
    running.finish_sign_in(&sign_in, stop, wait)
}

/// Opens OpenAI's page about Codex, for someone who does not have it yet.
#[tauri::command]
pub fn accounts_get_codex() {
    open_in_browser(codex::GET_CODEX_URL);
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
    if p.kind == Kind::ChatGpt || p.kind == Kind::Codex {
        return Err("This one uses sign-in, not a key.".into());
    }
    let key = Secret::new(key.trim().to_owned());
    if key.expose().is_empty() {
        set_provider_key(accounts.secrets.as_ref(), &p, &key).map_err(|e| e.to_string())?;
        let (plans, hears) = (
            settings.models.planner.as_deref() == Some(id.as_str()),
            settings.models.speech.as_deref() == Some(id.as_str()),
        );
        if plans || hears {
            if plans {
                settings.models.planner = None;
            }
            if hears {
                settings.models.speech = None;
            }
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
    } else if p.kind == Kind::Codex {
        list_codex_models(true)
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
            choose(
                &mut settings,
                p,
                model,
                crate::setup::speech_installed(&app),
            );
        }
    }
    store(&app)?
        .save(&settings)
        .map_err(|_| "The settings could not be saved.")?;
    Ok(status(&app, &accounts))
}

/// Chooses who turns speech into text: a connected provider that can,
/// `"system"` for the computer's own recogniser, or `None` for Juvo's model
/// on this computer. Juvo uses the change after a restart.
#[tauri::command]
pub fn accounts_voice(
    app: AppHandle,
    accounts: State<'_, Accounts>,
    id: Option<String>,
) -> Result<AccountsStatus, String> {
    let mut settings = load_settings(&app);
    match id {
        None => settings.models.speech = None,
        // Stays on this computer: the cloud switch is not touched.
        Some(id) if id == SYSTEM_SPEECH => {
            if OsSpeech::new()
                .languages(&settings.general.speech_languages)
                .is_empty()
            {
                return Err("This computer cannot turn speech into text by itself.".into());
            }
            settings.models.speech = Some(id);
        }
        Some(id) => {
            let found = accounts
                .found
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let p = provider(&settings, &found, &id).ok_or("No such provider.")?;
            if !can_transcribe(&p) {
                return Err("This account cannot turn speech into text.".into());
            }
            let id = p.id();
            if !settings.cloud.providers.iter().any(|s| s.id() == id) {
                settings.cloud.providers.push(p);
            }
            // The user's voice goes to this service: that is the cloud.
            settings.cloud.enabled = true;
            settings.models.speech = Some(id);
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

    #[test]
    fn the_chatgpt_hint_keeps_no_token_and_round_trips() {
        let signed_in = ChatGptAccount {
            email: Some("asha@example.com".into()),
            signed_in: true,
        };
        let hint = ChatGptHint::from(Some(&signed_in));
        let json = serde_json::to_string(&hint).unwrap();
        assert_eq!(
            json,
            r#"{"known":true,"signed_in":true,"email":"asha@example.com"}"#
        );
        let back: ChatGptHint = serde_json::from_str(&json).unwrap();
        assert_eq!(back.account(), Some(signed_in));
        // Never signed in: nothing to show.
        assert_eq!(ChatGptHint::from(None).account(), None);
    }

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
        choose(&mut s, usual(Kind::Anthropic), "some-model".into(), false);
        assert!(s.cloud.enabled);
        assert_eq!(s.models.planner.as_deref(), Some("anthropic"));
        let p = &s.cloud.providers[0];
        assert!(p.enabled);
        assert_eq!(p.model.as_deref(), Some("some-model"));
        assert!(s.validate().is_empty());
        // Choosing again changes the model and adds nothing.
        choose(&mut s, usual(Kind::Anthropic), "other".into(), false);
        assert_eq!(s.cloud.providers.len(), 1);
        assert_eq!(s.cloud.providers[0].model.as_deref(), Some("other"));
    }

    #[test]
    fn choosing_a_program_on_this_computer_leaves_the_cloud_off() {
        let mut s = Settings::default();
        choose(&mut s, local(), "llava".into(), false);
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

    #[test]
    fn openrouter_is_a_known_service_at_its_own_address() {
        let router = openrouter::provider();
        assert!(is_service(&router) && is_openrouter(&router));
        assert_eq!(
            provider(&Settings::default(), &[], &router.id()),
            Some(router.clone())
        );
        // Another server of the same kind is not taken for it.
        let other = CloudProvider {
            base_url: Some("https://example.com/v1".into()),
            ..router.clone()
        };
        assert!(!is_service(&other) && !is_openrouter(&other));
        let mut s = Settings::default();
        choose(&mut s, router.clone(), "some/model".into(), false);
        assert!(s.cloud.enabled);
        assert_eq!(s.models.planner, Some(router.id()));
        assert!(s.validate().is_empty());
    }

    #[test]
    fn an_account_that_can_hear_becomes_the_voice_unless_one_is_there() {
        // Claude cannot hear: the voice stays on this computer.
        let mut s = Settings::default();
        choose(&mut s, usual(Kind::Anthropic), "m".into(), false);
        assert_eq!(s.models.speech, None);
        // OpenAI and OpenRouter can.
        let mut s = Settings::default();
        choose(&mut s, usual(Kind::OpenAi), "m".into(), false);
        assert_eq!(s.models.speech.as_deref(), Some("openai"));
        assert!(s.validate().is_empty());
        // A voice chosen earlier is kept.
        choose(&mut s, openrouter::provider(), "m".into(), false);
        assert_eq!(s.models.speech.as_deref(), Some("openai"));
        // With a speech model already on this computer, nothing changes.
        let mut s = Settings::default();
        choose(&mut s, usual(Kind::OpenAi), "m".into(), true);
        assert_eq!(s.models.speech, None);
        // The ChatGPT plan does not allow sound.
        let mut s = Settings::default();
        choose(&mut s, usual(Kind::ChatGpt), "m".into(), false);
        assert_eq!(s.models.speech, None);
    }

    #[test]
    fn deepseek_is_a_known_service_with_a_key_not_a_sign_in() {
        let d = deepseek();
        assert!(is_service(&d) && !is_openrouter(&d));
        assert_eq!(service_name(&d), Some("DeepSeek"));
        assert_eq!(service_name(&openrouter::provider()), Some("OpenRouter"));
        assert_eq!(service_name(&usual(Kind::OpenAi)), None);
        assert!(!can_transcribe(&d));
        let mut s = Settings::default();
        choose(&mut s, d, "deepseek-flash".into(), false);
        assert!(s.cloud.enabled && s.validate().is_empty());
        assert_eq!(s.models.speech, None);
    }
}
