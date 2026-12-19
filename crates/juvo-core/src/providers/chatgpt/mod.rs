//! "Sign in with ChatGPT": the user's own ChatGPT plan pays for planning.
//!
//! This is OpenAI's official flow for apps that run on the user's computer
//! (developers.openai.com/siwc/token-sharing-open-source). The user signs in
//! on OpenAI's page in their own browser and approves Juvo there, and can
//! limit or disconnect Juvo in ChatGPT's settings. Juvo never sees their
//! password, their chats, or the sign-in of any other app.
//!
//! The renewable token lives in the OS keychain, the one-hour token only in
//! memory. Both are only ever sent to the fixed OpenAI addresses below.

mod id_token;
mod oauth;
mod sign_in;
mod vault;

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use ureq::Agent;

use super::base_url::Place;
use super::http::{self, Bearer};
use crate::brain::model::ModelError;
use crate::platform::{PlatformResult, Secret, SecretStore};

use oauth::OAuthError;
pub(in crate::providers) use sign_in::{read_target, reply};
pub use sign_in::{PendingSignIn, SignInError};

/// Where users see and limit what Juvo uses. Link to it next to the sign-in
/// and whenever a limit is reached.
pub const MANAGE_USAGE_URL: &str = "https://chatgpt.com/settings/usage";

const ENTRY: &str = "chatgpt.session";
/// Without this permission the plan does not pay for anything.
const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
/// Renew this long before the token ends.
const MARGIN: Duration = Duration::from_secs(120);

/// OpenAI's addresses. Only tests use others.
#[derive(Debug, Clone)]
pub(super) struct Endpoints {
    pub issuer: String,
    pub authorize: String,
    pub token: String,
    pub revoke: String,
    pub keys: String,
    pub api: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        let at = |path: &str| format!("https://auth.openai.com{path}");
        Self {
            issuer: at(""),
            authorize: at("/api/accounts/authorize"),
            token: at("/api/accounts/oauth/token"),
            revoke: at("/api/accounts/oauth/revoke"),
            keys: at("/.well-known/jwks.json"),
            api: "https://api.openai.com/v1".into(),
        }
    }
}

/// What the keychain holds. Has no `Debug`, because of the token.
#[derive(Clone, Serialize, Deserialize)]
struct Record {
    /// Names this installation to OpenAI. Random, says nothing about the user.
    host_id: String,
    /// Juvo's registration for this account, given by OpenAI at first sign-in.
    client_id: Option<String>,
    subject: Option<String>,
    email: Option<String>,
    refresh_token: Option<String>,
    /// The user declined plan use before, so the page must ask again.
    #[serde(default)]
    ask_again: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub email: Option<String>,
    pub signed_in: bool,
}

fn account_of(record: Option<&Record>) -> Option<Account> {
    let r = record?;
    r.client_id.as_ref()?;
    Some(Account {
        email: r.email.clone(),
        signed_in: r.refresh_token.is_some(),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignedOut {
    /// When false, OpenAI could not be told. The user can disconnect Juvo in
    /// ChatGPT's settings instead.
    pub confirmed: bool,
}

struct Access {
    token: String,
    /// Wall-clock time: other clocks stand still while a computer sleeps.
    until: SystemTime,
}

#[derive(Default)]
struct State {
    record: Option<Record>,
    access: Option<Access>,
    /// The keychain was asked this run. If reading failed (on macOS, the
    /// user said no to the system's question), it is not asked again at
    /// every look, which would bring the question back each time.
    asked: bool,
}

/// The user's ChatGPT sign-in. Keep one for the whole app: tokens change at
/// every renewal, and two copies would cancel each other's.
pub struct ChatGpt {
    store: Arc<dyn SecretStore>,
    endpoints: Endpoints,
    agent: Agent,
    state: Mutex<State>,
}

impl ChatGpt {
    pub fn new(store: Arc<dyn SecretStore>) -> Self {
        Self::with_endpoints(store, Endpoints::default())
    }

    pub(super) fn with_endpoints(store: Arc<dyn SecretStore>, endpoints: Endpoints) -> Self {
        let wait = Duration::from_secs(30);
        Self {
            store,
            endpoints,
            agent: http::agent(Place::Internet, Duration::from_secs(10), wait),
            state: Mutex::new(State::default()),
        }
    }

    pub(super) fn api_url(&self) -> &str {
        &self.endpoints.api
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Reads the keychain once, on first use.
    fn loaded(&self) -> PlatformResult<MutexGuard<'_, State>> {
        let mut s = self.state();
        if s.record.is_none() && !s.asked {
            s.asked = true;
            s.record = vault::load(self.store.as_ref(), ENTRY)?
                .and_then(|text| serde_json::from_str(text.expose()).ok());
        }
        Ok(s)
    }

    fn save(&self, record: &Record) -> PlatformResult<()> {
        let text = serde_json::to_string(record).unwrap_or_default();
        vault::save(self.store.as_ref(), ENTRY, &Secret::new(text))
    }

    /// The account Juvo knows, signed in or not. `None` before first use.
    /// Reads the keychain the first time.
    pub fn account(&self) -> PlatformResult<Option<Account>> {
        Ok(account_of(self.loaded()?.record.as_ref()))
    }

    /// The account, if the keychain was read (or a sign-in finished) this
    /// run; `None` if not yet. Never reads the keychain, so listing accounts
    /// never makes macOS ask for the user's password.
    pub fn known_account(&self) -> Option<Option<Account>> {
        let s = self.state();
        (s.record.is_some() || s.asked).then(|| account_of(s.record.as_ref()))
    }

    /// Ends the sign-in here and at OpenAI. The registration is kept, so
    /// signing in again is quick.
    pub fn sign_out(&self) -> PlatformResult<SignedOut> {
        let mut s = self.loaded()?;
        s.access = None;
        let Some(mut record) = s.record.clone() else {
            return Ok(SignedOut { confirmed: true });
        };
        let confirmed = match (record.refresh_token.take(), &record.client_id) {
            (Some(token), Some(client)) => {
                oauth::revoke(&self.agent, &self.endpoints.revoke, client, &token).is_ok()
            }
            _ => true,
        };
        self.save(&record)?;
        s.record = Some(record);
        Ok(SignedOut { confirmed })
    }

    /// A token that is good for at least the next request.
    fn access_token(&self) -> Result<String, ModelError> {
        let mut s = self
            .loaded()
            .map_err(|_| ModelError::Backend("the keychain could not be read".into()))?;
        if let Some(a) = &s.access {
            if a.until > SystemTime::now() + MARGIN {
                return Ok(a.token.clone());
            }
        }
        // The lock is held while renewing: each renewable token works once.
        let record = s.record.clone().ok_or(ModelError::SignedOut)?;
        let (Some(client), Some(refresh)) = (&record.client_id, &record.refresh_token) else {
            return Err(ModelError::SignedOut);
        };
        let tokens = match oauth::refresh(&self.agent, &self.endpoints, client, refresh) {
            Ok(t) => t,
            Err(OAuthError::Ended) => {
                let ended = Record {
                    refresh_token: None,
                    ..record
                };
                let _ = self.save(&ended);
                *s = State {
                    record: Some(ended),
                    access: None,
                    asked: true,
                };
                return Err(ModelError::SignedOut);
            }
            Err(OAuthError::Unreachable) => {
                return Err(ModelError::Unreachable("auth.openai.com".into()))
            }
            Err(OAuthError::Rejected) => return Err(ModelError::Unauthorized),
        };
        let renewed = Record {
            refresh_token: tokens.refresh_token.clone().or(record.refresh_token),
            ..record
        };
        // If the keychain fails now, this run still works and the next start
        // asks the user to sign in.
        let _ = self.save(&renewed);
        s.record = Some(renewed);
        if !tokens.allows(PLAN_SCOPE) {
            return Err(ModelError::PlanUnavailable);
        }
        s.access = Some(Access::from(&tokens));
        Ok(tokens.access_token)
    }
}

impl From<&oauth::Tokens> for Access {
    fn from(t: &oauth::Tokens) -> Self {
        Self {
            token: t.access_token.clone(),
            until: SystemTime::now() + Duration::from_secs(t.expires_in),
        }
    }
}

impl Bearer for ChatGpt {
    fn token(&self) -> Result<String, ModelError> {
        self.access_token()
    }

    fn forget(&self) {
        self.state().access = None;
    }
}

/// `n` random bytes as text that is safe in addresses.
pub(in crate::providers) fn random_text(n: usize) -> Result<String, SignInError> {
    use base64::prelude::{Engine, BASE64_URL_SAFE_NO_PAD};
    let mut bytes = vec![0; n];
    getrandom::fill(&mut bytes).map_err(|_| SignInError::Local)?;
    Ok(BASE64_URL_SAFE_NO_PAD.encode(bytes))
}

/// A random (version 4) UUID in the form OpenAI asks for.
fn new_host_id() -> Result<String, SignInError> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|_| SignInError::Local)?;
    b[6] = b[6] & 0x0F | 0x40;
    b[8] = b[8] & 0x3F | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!(
        "urn:uuid:{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

#[cfg(test)]
pub(super) mod tests;
