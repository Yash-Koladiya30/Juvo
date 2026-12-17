//! Checking who signed in: the ID token must be signed by OpenAI, for this
//! registration and this very attempt.

use std::io::Read;

use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{decode, decode_header, Algorithm, DecodingKey, Validation};
use serde::Deserialize;
use ureq::Agent;

use super::sign_in::SignInError;
use super::Endpoints;

#[derive(Debug, Deserialize)]
pub(super) struct Identity {
    pub sub: String,
    pub email: Option<String>,
    nonce: Option<String>,
}

pub(super) fn fetch_keys(agent: &Agent, endpoints: &Endpoints) -> Result<JwkSet, SignInError> {
    let resp = agent
        .get(&endpoints.keys)
        .call()
        .map_err(|_| SignInError::Unreachable)?;
    if !resp.status().is_success() {
        return Err(SignInError::Unreachable);
    }
    let reader = resp.into_body().into_reader().take(1 << 20);
    serde_json::from_reader(reader).map_err(|_| SignInError::NotVerified)
}

pub(super) fn verify(
    token: &str,
    keys: &JwkSet,
    issuer: &str,
    client_id: &str,
    nonce: &str,
) -> Result<Identity, SignInError> {
    let bad = |_| SignInError::NotVerified;
    let header = decode_header(token).map_err(bad)?;
    let key = header
        .kid
        .and_then(|kid| keys.find(&kid))
        .ok_or(SignInError::NotVerified)?;
    // Never the algorithm the token asks for.
    let mut rules = Validation::new(Algorithm::RS256);
    rules.set_audience(&[client_id]);
    rules.set_issuer(&[issuer]);
    rules.set_required_spec_claims(&["exp", "aud", "iss", "sub"]);
    let key = DecodingKey::from_jwk(key).map_err(bad)?;
    let who = decode::<Identity>(token, &key, &rules).map_err(bad)?.claims;
    if who.sub.is_empty() || who.nonce.as_deref() != Some(nonce) {
        return Err(SignInError::NotVerified);
    }
    Ok(who)
}
