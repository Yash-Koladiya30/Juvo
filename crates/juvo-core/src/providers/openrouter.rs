//! "Sign in with OpenRouter", from OpenRouter's public documentation: the
//! user approves Juvo on OpenRouter's page in their own browser, and
//! OpenRouter hands back an API key on that user's account. One account
//! there reaches models from many companies, paid from the user's credits.
//!
//! The key is all there is: no renewal, no session. It goes to the keychain
//! like any other provider key, for the address in [`BASE_URL`] only. The
//! user ends it by deleting the key in OpenRouter's settings.

use std::io::Read;
use std::net::TcpListener;
use std::time::{Duration, Instant};

use base64::prelude::{Engine, BASE64_URL_SAFE_NO_PAD};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::base_url::Place;
use super::chatgpt::{random_text, read_target, reply, SignInError};
use super::http;
use crate::platform::Secret;
use crate::settings::{CloudProvider, CloudProviderKind};
use crate::stop::StopToken;

/// Where OpenRouter answers in OpenAI's chat format.
pub const BASE_URL: &str = "https://openrouter.ai/api/v1";
/// Where the user sees and deletes the keys of their account.
pub const MANAGE_KEYS_URL: &str = "https://openrouter.ai/settings/keys";
const AUTHORIZE: &str = "https://openrouter.ai/auth";
const KEYS: &str = "https://openrouter.ai/api/v1/auth/keys";
const CALLBACK: &str = "/callback";
/// The label of the key in the user's OpenRouter account.
const KEY_LABEL: &str = "Juvo";
const MAX_BODY: u64 = 64 << 10;

/// OpenRouter as a provider in the settings. Switched off, no model chosen.
pub fn provider() -> CloudProvider {
    CloudProvider {
        kind: CloudProviderKind::OpenAiCompatible,
        enabled: false,
        base_url: Some(BASE_URL.into()),
        model: None,
        send_screenshots: true,
    }
}

/// A sign-in waiting for the user. Open [`Self::url`] in the user's browser,
/// then call [`Self::finish`] off the main thread.
pub struct PendingSignIn {
    listeners: Vec<TcpListener>,
    state: String,
    verifier: String,
    url: String,
    keys_url: String,
}

pub fn begin_sign_in() -> Result<PendingSignIn, SignInError> {
    begin(AUTHORIZE, KEYS)
}

fn begin(authorize: &str, keys_url: &str) -> Result<PendingSignIn, SignInError> {
    let first = TcpListener::bind("127.0.0.1:0").map_err(|_| SignInError::Local)?;
    let port = first.local_addr().map_err(|_| SignInError::Local)?.port();
    let mut listeners = vec![first];
    // OpenRouter wants "localhost" in the address, which a browser may look
    // up as either kind of local address.
    if let Ok(other) = TcpListener::bind(("::1", port)) {
        listeners.push(other);
    }
    let state = random_text(32)?;
    let verifier = random_text(48)?;
    let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair(
            "callback_url",
            &format!("http://localhost:{port}{CALLBACK}"),
        )
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("key_label", KEY_LABEL)
        .append_pair("state", &state)
        .finish();
    Ok(PendingSignIn {
        listeners,
        state,
        verifier,
        url: format!("{authorize}?{query}"),
        keys_url: keys_url.into(),
    })
}

impl PendingSignIn {
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Waits until the user is done in the browser, or `timeout`, or `stop`.
    /// Returns the new key; the caller stores it in the keychain.
    pub fn finish(self, stop: &StopToken, timeout: Duration) -> Result<Secret, SignInError> {
        for l in &self.listeners {
            l.set_nonblocking(true).map_err(|_| SignInError::Local)?;
        }
        let end = Instant::now() + timeout;
        loop {
            if stop.is_stopped() {
                return Err(SignInError::Cancelled);
            }
            if Instant::now() >= end {
                return Err(SignInError::TimedOut);
            }
            let Some(mut stream) = self
                .listeners
                .iter()
                .find_map(|l| l.accept().ok())
                .map(|(s, _)| s)
            else {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            };
            // Anything that is not the answer to this attempt is turned
            // away, and the wait goes on.
            let Some(code) = read_target(&stream).and_then(|t| self.code_in(&t)) else {
                reply(&mut stream, "404 Not Found", "Nothing here.");
                continue;
            };
            let result = code.and_then(|code| self.exchange(&code));
            reply(
                &mut stream,
                "200 OK",
                if result.is_ok() {
                    "Juvo is connected to your OpenRouter account. You can close this page and go back to Juvo."
                } else {
                    "Juvo was not connected. You can close this page and go back to Juvo."
                },
            );
            return result;
        }
    }

    /// `None` for requests that have nothing to do with this attempt.
    fn code_in(&self, target: &str) -> Option<Result<String, SignInError>> {
        let query = target.strip_prefix(CALLBACK)?.strip_prefix('?')?;
        let (mut state, mut code, mut error) = (None, None, false);
        for (k, v) in form_urlencoded::parse(query.as_bytes()) {
            match k.as_ref() {
                "state" => state = Some(v.into_owned()),
                "code" => code = Some(v.into_owned()),
                "error" => error = true,
                _ => {}
            }
        }
        if state.as_deref() != Some(&self.state) {
            return None;
        }
        Some(match code.filter(|c| !c.is_empty()) {
            Some(code) if !error => Ok(code),
            _ => Err(SignInError::Declined),
        })
    }

    fn exchange(&self, code: &str) -> Result<Secret, SignInError> {
        let wait = Duration::from_secs(30);
        let agent = http::agent(Place::Internet, Duration::from_secs(10), wait);
        let body = json!({
            "code": code,
            "code_verifier": self.verifier,
            "code_challenge_method": "S256",
        });
        let resp = agent
            .post(&self.keys_url)
            .header("content-type", "application/json")
            .header("accept", "application/json")
            .send(body.to_string())
            .map_err(|_| SignInError::Unreachable)?;
        let status = resp.status().as_u16();
        let mut bytes = Vec::new();
        resp.into_body()
            .into_reader()
            .take(MAX_BODY)
            .read_to_end(&mut bytes)
            .map_err(|_| SignInError::Unreachable)?;
        match status {
            200..=299 => {}
            500..=599 | 408 | 429 => return Err(SignInError::Unreachable),
            _ => return Err(SignInError::Rejected),
        }
        let answer: Value = serde_json::from_slice(&bytes).map_err(|_| SignInError::Rejected)?;
        match answer["key"].as_str().map(str::trim) {
            Some(key) if !key.is_empty() => Ok(Secret::new(key.to_owned())),
            _ => Err(SignInError::Rejected),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io::Write;
    use std::net::TcpStream;

    use super::*;
    use crate::providers::test_server::{Answer, TestServer};

    fn params(url: &str) -> HashMap<String, String> {
        let query = url.split_once('?').unwrap().1;
        form_urlencoded::parse(query.as_bytes())
            .into_owned()
            .collect()
    }

    /// What the browser does when OpenRouter sends it back.
    fn visit(callback: &str, query: &str) -> String {
        let rest = callback.strip_prefix("http://localhost:").unwrap();
        let (port, path) = rest.split_once('/').unwrap();
        let mut s = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        write!(s, "GET /{path}{query} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut text = String::new();
        let _ = s.read_to_string(&mut text);
        text
    }

    fn sign_in(
        server: &TestServer,
        answer: impl FnOnce(&HashMap<String, String>) -> String + Send,
    ) -> (HashMap<String, String>, String, Result<Secret, SignInError>) {
        let pending = begin(
            "https://openrouter.test/auth",
            &format!("{}/auth/keys", server.url),
        )
        .unwrap();
        let p = params(pending.url());
        let (page, result) = std::thread::scope(|s| {
            let browser = s.spawn(|| visit(&p["callback_url"], &answer(&p)));
            let result = pending.finish(&StopToken::new(), Duration::from_secs(5));
            (browser.join().unwrap(), result)
        });
        (p, page, result)
    }

    #[test]
    fn signs_in_and_returns_the_key() {
        let server =
            TestServer::start(|_| Answer::json(&json!({"key": "the-key", "user_id": "u"})));
        let (p, page, result) = sign_in(&server, |p| format!("?code=abc&state={}", p["state"]));
        assert_eq!(result.unwrap().expose(), "the-key");
        assert!(page.contains("Juvo is connected"));
        assert_eq!(p["code_challenge_method"], "S256");
        assert_eq!(p["key_label"], "Juvo");
        assert!(p["callback_url"].starts_with("http://localhost:"));
        // The exchange proves this app started the sign-in.
        let sent = &server.requests()[0];
        assert_eq!(
            (sent.method.as_str(), sent.path.as_str()),
            ("POST", "/auth/keys")
        );
        assert_eq!(sent.body["code"], "abc");
        assert_eq!(sent.body["code_challenge_method"], "S256");
        let verifier = sent.body["code_verifier"].as_str().unwrap();
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        assert_eq!(p["code_challenge"], challenge);
        // The verifier never travels in an address.
        assert!(!p.values().any(|v| v == verifier));
    }

    #[test]
    fn an_answer_for_another_attempt_is_turned_away() {
        let server = TestServer::start(|_| Answer::json(&json!({"key": "k"})));
        let pending = begin(
            "https://openrouter.test/auth",
            &format!("{}/auth/keys", server.url),
        )
        .unwrap();
        let p = params(pending.url());
        let stop = StopToken::new();
        let result = std::thread::scope(|s| {
            let waiting = s.spawn(|| pending.finish(&stop, Duration::from_secs(5)));
            assert!(visit(&p["callback_url"], "?code=abc&state=someone-else").contains("404"));
            assert!(visit(&p["callback_url"], "?code=abc").contains("404"));
            stop.stop();
            waiting.join().unwrap()
        });
        assert_eq!(result.unwrap_err(), SignInError::Cancelled);
        assert!(server.requests().is_empty());
    }

    #[test]
    fn saying_no_or_a_refused_code_does_not_connect() {
        let server = TestServer::start(|_| Answer::json(&json!({"error": "no"})).status(403));
        let (_, page, result) = sign_in(&server, |p| format!("?error=denied&state={}", p["state"]));
        assert_eq!(result.unwrap_err(), SignInError::Declined);
        assert!(page.contains("was not connected"));
        assert!(server.requests().is_empty());
        let (_, page, result) = sign_in(&server, |p| format!("?code=old&state={}", p["state"]));
        assert_eq!(result.unwrap_err(), SignInError::Rejected);
        assert!(page.contains("was not connected"));
    }

    #[test]
    fn an_answer_without_a_key_is_not_a_sign_in() {
        let server = TestServer::start(|_| Answer::json(&json!({"key": "  "})));
        let (_, _, result) = sign_in(&server, |p| format!("?code=abc&state={}", p["state"]));
        assert_eq!(result.unwrap_err(), SignInError::Rejected);
    }

    #[test]
    fn times_out() {
        let pending = begin("https://openrouter.test/auth", "http://127.0.0.1:9/keys").unwrap();
        let result = pending.finish(&StopToken::new(), Duration::from_millis(120));
        assert_eq!(result.unwrap_err(), SignInError::TimedOut);
    }

    #[test]
    fn the_provider_is_openrouters_address_and_off() {
        let p = provider();
        assert!(!p.enabled);
        assert_eq!(p.base_url.as_deref(), Some(BASE_URL));
        assert!(p.id().starts_with("openai_compatible."));
    }
}
