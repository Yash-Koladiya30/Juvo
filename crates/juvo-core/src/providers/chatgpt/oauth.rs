//! The token requests: exchange, renew, revoke.

use std::io::Read;

use serde::Deserialize;
use serde_json::Value;
use ureq::Agent;

use super::Endpoints;

/// What the tokens are for.
pub(super) const RESOURCE: &str = "https://api.openai.com/v1";
const MAX_BODY: u64 = 256 << 10;

/// Has no `Debug`, because of the tokens.
#[derive(Deserialize)]
pub(super) struct Tokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub id_token: Option<String>,
    #[serde(default = "one_hour")]
    pub expires_in: u64,
    /// Space-separated.
    pub scope: Option<String>,
}

fn one_hour() -> u64 {
    3600
}

impl Tokens {
    /// A renewal may leave the scope out, which means it did not change.
    pub fn allows(&self, scope: &str) -> bool {
        self.scope
            .as_ref()
            .is_none_or(|s| s.split(' ').any(|x| x == scope))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OAuthError {
    /// No connection, or a problem at OpenAI. The sign-in is still good.
    Unreachable,
    /// The sign-in is over; the user has to sign in again.
    Ended,
    Rejected,
}

pub(super) fn exchange(
    agent: &Agent,
    endpoints: &Endpoints,
    client_id: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> Result<Tokens, OAuthError> {
    tokens(post(
        agent,
        &endpoints.token,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", client_id),
            ("code", code),
            ("code_verifier", verifier),
            ("redirect_uri", redirect_uri),
            ("resource", RESOURCE),
        ],
    )?)
}

pub(super) fn refresh(
    agent: &Agent,
    endpoints: &Endpoints,
    client_id: &str,
    refresh_token: &str,
) -> Result<Tokens, OAuthError> {
    tokens(post(
        agent,
        &endpoints.token,
        &[
            ("grant_type", "refresh_token"),
            ("client_id", client_id),
            ("refresh_token", refresh_token),
            ("resource", RESOURCE),
        ],
    )?)
}

pub(super) fn revoke(
    agent: &Agent,
    url: &str,
    client_id: &str,
    refresh_token: &str,
) -> Result<(), OAuthError> {
    post(
        agent,
        url,
        &[
            ("token", refresh_token),
            ("token_type_hint", "refresh_token"),
            ("client_id", client_id),
        ],
    )
    .map(|_| ())
}

fn tokens(body: Value) -> Result<Tokens, OAuthError> {
    serde_json::from_value(body).map_err(|_| OAuthError::Rejected)
}

fn post(agent: &Agent, url: &str, form: &[(&str, &str)]) -> Result<Value, OAuthError> {
    let body = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(form)
        .finish();
    let resp = agent
        .post(url)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("accept", "application/json")
        .send(body)
        .map_err(|_| OAuthError::Unreachable)?;
    let status = resp.status().as_u16();
    let mut bytes = Vec::new();
    resp.into_body()
        .into_reader()
        .take(MAX_BODY)
        .read_to_end(&mut bytes)
        .map_err(|_| OAuthError::Unreachable)?;
    // Revoking answers with an empty body.
    let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();
    match status {
        200..=299 => Ok(body),
        500..=599 | 408 | 429 => Err(OAuthError::Unreachable),
        _ => Err(refusal(&body)),
    }
}

fn refusal(body: &Value) -> OAuthError {
    let e = &body["error"];
    let code = e
        .as_str()
        .or_else(|| e["code"].as_str())
        .unwrap_or_default();
    match code {
        "invalid_grant"
        | "invalid_refresh_token"
        | "token_expired"
        | "refresh_token_expired"
        | "refresh_token_invalidated"
        | "refresh_token_reused" => OAuthError::Ended,
        _ => OAuthError::Rejected,
    }
}
