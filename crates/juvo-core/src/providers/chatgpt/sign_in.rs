//! The sign-in itself: the user's browser opens OpenAI's page, and OpenAI
//! sends it back to a small one-time listener on this computer.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use base64::prelude::{Engine, BASE64_URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

use super::oauth::{self, note, safe, OAuthError, RESOURCE};
use super::{id_token, new_host_id, random_text, Access, Account, ChatGpt, Record, PLAN_SCOPE};
use crate::platform::PlatformError;
use crate::stop::StopToken;

/// Shown to the user on OpenAI's page.
const APP_NAME: &str = "Juvo";
/// Asks OpenAI to register Juvo for this user.
const NEW_CLIENT: &str = "dynamic_agent_client";
const CALLBACK: &str = "/auth/callback";
const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
const MAX_REQUEST: u64 = 32 << 10;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SignInError {
    #[error("you did not allow Juvo to use your ChatGPT plan")]
    Declined,
    #[error("the sign-in took too long")]
    TimedOut,
    #[error("the sign-in was cancelled")]
    Cancelled,
    #[error("that is a different ChatGPT account than before")]
    OtherAccount,
    #[error("OpenAI's answer could not be verified")]
    NotVerified,
    #[error("OpenAI did not accept the sign-in")]
    Rejected,
    #[error("cannot reach OpenAI")]
    Unreachable,
    #[error("this computer could not start the sign-in")]
    Local,
    #[error("the sign-in could not be saved: {0}")]
    Keychain(#[from] PlatformError),
}

impl From<OAuthError> for SignInError {
    fn from(e: OAuthError) -> Self {
        match e {
            OAuthError::Unreachable => SignInError::Unreachable,
            OAuthError::Ended | OAuthError::Rejected => SignInError::Rejected,
        }
    }
}

/// A sign-in waiting for the user. Open [`Self::url`] in the user's browser,
/// then call [`Self::finish`] off the main thread.
pub struct PendingSignIn<'a> {
    chatgpt: &'a ChatGpt,
    listener: TcpListener,
    redirect_uri: String,
    state: String,
    nonce: String,
    verifier: String,
    record: Record,
    /// Signing in again to the account in `record`.
    returning: bool,
    url: String,
}

impl ChatGpt {
    /// `other_account` starts fresh instead of returning to the known one.
    pub fn begin_sign_in(&self, other_account: bool) -> Result<PendingSignIn<'_>, SignInError> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|_| SignInError::Local)?;
        let port = listener
            .local_addr()
            .map_err(|_| SignInError::Local)?
            .port();
        let redirect_uri = format!("http://127.0.0.1:{port}{CALLBACK}");
        let known = self.loaded()?.record.clone();
        let mut record = match known {
            Some(r) => r,
            None => {
                let r = Record {
                    host_id: new_host_id()?,
                    client_id: None,
                    subject: None,
                    email: None,
                    refresh_token: None,
                    ask_again: false,
                };
                // Must stay the same even if this first attempt fails.
                self.save(&r)?;
                self.state().record = Some(r.clone());
                r
            }
        };
        if other_account {
            record = Record {
                client_id: None,
                subject: None,
                email: None,
                refresh_token: None,
                ask_again: false,
                ..record
            };
        }
        let returning = record.client_id.is_some();
        let (state, nonce) = (random_text(32)?, random_text(32)?);
        let verifier = random_text(48)?;
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));

        let mut query = form_urlencoded::Serializer::new(String::new());
        query
            .append_pair(
                "client_id",
                record.client_id.as_deref().unwrap_or(NEW_CLIENT),
            )
            .append_pair("ext_agent_host_id", &record.host_id)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("scope", SCOPES)
            .append_pair("resource", RESOURCE)
            .append_pair("state", &state)
            .append_pair("nonce", &nonce)
            .append_pair("code_challenge_method", "S256")
            .append_pair("code_challenge", &challenge);
        if !returning {
            query.append_pair("agent_name_hint", APP_NAME);
        } else if let Some(email) = &record.email {
            query.append_pair("login_hint", email);
        }
        if record.ask_again {
            query.append_pair("prompt", "consent");
        }
        let url = format!("{}?{}", self.endpoints.authorize, query.finish());
        Ok(PendingSignIn {
            chatgpt: self,
            listener,
            redirect_uri,
            state,
            nonce,
            verifier,
            record,
            returning,
            url,
        })
    }
}

impl PendingSignIn<'_> {
    /// Can hold the user's email address: do not log it.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Waits until the user is done in the browser, or `timeout`, or `stop`.
    pub fn finish(self, stop: &StopToken, timeout: Duration) -> Result<Account, SignInError> {
        self.listener
            .set_nonblocking(true)
            .map_err(|_| SignInError::Local)?;
        let end = Instant::now() + timeout;
        loop {
            if stop.is_stopped() {
                return Err(SignInError::Cancelled);
            }
            if Instant::now() >= end {
                return Err(SignInError::TimedOut);
            }
            let Ok((mut stream, _)) = self.listener.accept() else {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            };
            // Anything that is not OpenAI's answer to this attempt is turned
            // away, and the wait goes on.
            match self.read_callback(&stream) {
                None => reply(&mut stream, "404 Not Found", "Nothing here."),
                Some(Err(e)) => {
                    reply(
                        &mut stream,
                        "200 OK",
                        "Juvo was not connected. You can close this page and go back to Juvo.",
                    );
                    if e == SignInError::Declined {
                        self.remember_decline();
                    }
                    return Err(e);
                }
                Some(Ok(callback)) => {
                    let result = self.complete(&callback);
                    reply(
                        &mut stream,
                        "200 OK",
                        if result.is_ok() {
                            "Juvo is connected to your ChatGPT plan. You can close this page and go back to Juvo."
                        } else {
                            "Juvo was not connected. You can close this page and go back to Juvo."
                        },
                    );
                    return result;
                }
            }
        }
    }

    /// `None` for requests that have nothing to do with this attempt.
    fn read_callback(&self, stream: &TcpStream) -> Option<Result<Callback, SignInError>> {
        let target = read_target(stream)?;
        let query = target.strip_prefix(CALLBACK)?.strip_prefix('?')?;
        let mut c = Callback::default();
        let mut state = None;
        let mut error = None;
        let mut issuer = None;
        for (k, v) in form_urlencoded::parse(query.as_bytes()) {
            match k.as_ref() {
                "state" => state = Some(v.into_owned()),
                "code" => c.code = v.into_owned(),
                "client_id" => c.client_id = Some(v.into_owned()),
                "scope" => c.scope = Some(v.into_owned()),
                "error" => error = Some(v.into_owned()),
                "iss" => issuer = Some(v.into_owned()),
                _ => {}
            }
        }
        if state.as_deref() != Some(&self.state)
            || issuer.is_some_and(|i| i != self.chatgpt.endpoints.issuer)
        {
            return None;
        }
        Some(match error.as_deref() {
            Some("access_denied") => Err(SignInError::Declined),
            Some(other) => {
                note(&format!("OpenAI's page answered error {}", safe(other)));
                Err(SignInError::Rejected)
            }
            None if c.code.is_empty() => {
                note("OpenAI's page answered without a code");
                Err(SignInError::Rejected)
            }
            None => Ok(c),
        })
    }

    fn complete(&self, callback: &Callback) -> Result<Account, SignInError> {
        let client_id = match (&self.record.client_id, &callback.client_id) {
            // Returning: the registration must be the one that was asked for.
            (Some(known), given) if given.as_ref().is_none_or(|g| g == known) => known.clone(),
            (None, Some(new)) if !new.is_empty() && new != NEW_CLIENT => new.clone(),
            (_, given) => {
                note(match given.as_deref() {
                    None => "OpenAI's page answered without the new registration (client_id)",
                    Some(NEW_CLIENT) | Some("") => {
                        "OpenAI's page answered with no real registration"
                    }
                    Some(_) => "OpenAI's page answered with a different registration",
                });
                return Err(SignInError::NotVerified);
            }
        };
        let gpt = self.chatgpt;
        let tokens = oauth::exchange(
            &gpt.agent,
            &gpt.endpoints,
            &client_id,
            &callback.code,
            &self.verifier,
            &self.redirect_uri,
        )?;
        let keys = id_token::fetch_keys(&gpt.agent, &gpt.endpoints)?;
        let id_token = tokens.id_token.as_deref().ok_or_else(|| {
            note("OpenAI's token answer has no ID token");
            SignInError::NotVerified
        })?;
        let who = id_token::verify(
            id_token,
            &keys,
            &gpt.endpoints.issuer,
            &client_id,
            &self.nonce,
        )?;
        if self.returning && self.record.subject.as_ref().is_some_and(|s| *s != who.sub) {
            return Err(SignInError::OtherAccount);
        }
        // What the user allowed: the token answer says so, or else the page's
        // answer does ("the callback may also include `scope`").
        let granted = tokens.scope.as_ref().or(callback.scope.as_ref());
        let allowed = granted.is_some_and(|s| s.split(' ').any(|x| x == PLAN_SCOPE));
        if !allowed {
            note(match granted {
                None => "neither answer says what was allowed (no scope)",
                Some(_) => "use of the ChatGPT plan was not allowed (scope)",
            });
        }
        let record = Record {
            host_id: self.record.host_id.clone(),
            client_id: Some(client_id),
            subject: Some(who.sub),
            email: who.email.clone(),
            refresh_token: tokens.refresh_token.clone().filter(|_| allowed),
            ask_again: !allowed,
        };
        gpt.save(&record).inspect_err(|_| {
            note("the sign-in could not be saved in the keychain");
        })?;
        let mut s = gpt.state();
        let before = s.record.replace(record);
        self.end_other_account(before);
        s.access = allowed.then(|| Access::from(&tokens));
        if !allowed {
            return Err(SignInError::Declined);
        }
        Ok(Account {
            email: who.email,
            signed_in: true,
        })
    }

    /// After switching accounts, the old one's sign-in is not left open.
    fn end_other_account(&self, before: Option<Record>) {
        let Some(Record {
            client_id: Some(client),
            refresh_token: Some(token),
            ..
        }) = before
        else {
            return;
        };
        if !self.returning {
            let gpt = self.chatgpt;
            let _ = oauth::revoke(&gpt.agent, &gpt.endpoints.revoke, &client, &token);
        }
    }

    /// Next time OpenAI's page must ask again instead of repeating the "no".
    fn remember_decline(&self) {
        if self.returning {
            let record = Record {
                ask_again: true,
                ..self.record.clone()
            };
            let _ = self.chatgpt.save(&record);
            self.chatgpt.state().record = Some(record);
        }
    }
}

#[derive(Debug, Default)]
struct Callback {
    code: String,
    client_id: Option<String>,
    /// Space-separated, as OpenAI's page granted it.
    scope: Option<String>,
}

/// The path and query of a GET request.
pub(in crate::providers) fn read_target(stream: &TcpStream) -> Option<String> {
    let wait = Some(Duration::from_secs(2));
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(wait).ok()?;
    stream.set_write_timeout(wait).ok()?;
    let mut reader = BufReader::new(stream.try_clone().ok()?.take(MAX_REQUEST));
    let mut first = String::new();
    reader.read_line(&mut first).ok()?;
    // Read the rest, or closing the connection would cut off the answer.
    let mut line = String::new();
    while reader.read_line(&mut line).ok()? > 2 {
        line.clear();
    }
    let mut words = first.split(' ');
    (words.next()? == "GET").then_some(())?;
    words.next().map(str::to_owned)
}

pub(in crate::providers) fn reply(stream: &mut TcpStream, status: &str, text: &str) {
    let body = format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Juvo</title>\
         <body style=\"font:18px system-ui;margin:20vh auto;max-width:30rem;text-align:center\">\
         <p>{text}</p></body></html>"
    );
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}
