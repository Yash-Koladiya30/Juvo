//! HTTP to model servers: no redirects, no proxy for local servers, and
//! errors that never carry what a server wrote.

use std::io::{self, BufReader, Read};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use ureq::http::Response;
use ureq::{Agent, Body, Error as UreqError};

use super::base_url::{BaseUrl, Place};
use super::responses::plan_error;
use crate::brain::model::ModelError;

/// Only the start of an error answer is read.
const MAX_ERROR_BODY: u64 = 64 << 10;
/// Model lists can be long, but not this long.
const MAX_JSON_BODY: u64 = 16 << 20;

/// A sign-in whose token changes over time.
pub(super) trait Bearer: Send + Sync {
    fn token(&self) -> Result<String, ModelError>;
    /// The server turned the last token down: get a new one next time.
    fn forget(&self);
}

pub(super) struct Http {
    agent: Agent,
    base: BaseUrl,
    /// Includes the API key, so this type has no `Debug`.
    headers: Vec<(&'static str, String)>,
    bearer: Option<Arc<dyn Bearer>>,
}

/// HTTP settings every connection shares.
pub(super) fn agent(place: Place, connect: Duration, wait: Duration) -> Agent {
    let mut config = Agent::config_builder()
        .user_agent("Juvo")
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .http_status_as_error(false)
        // A redirect could carry the prompt and key to another host.
        .max_redirects(0)
        .max_redirects_will_error(false)
        .timeout_connect(Some(connect))
        .timeout_recv_response(Some(wait))
        .timeout_per_read(Some(wait));
    if place != Place::Internet {
        config = config.proxy(None);
    }
    config.build().new_agent()
}

/// Why a request failed, with what the caller needs to react.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Failure {
    pub error: ModelError,
    pub status: Option<u16>,
    /// The request field the server objects to, when it says.
    pub field: Option<String>,
}

impl Failure {
    /// Worth asking again in a moment.
    pub fn is_brief(&self) -> bool {
        matches!(self.status, Some(408 | 429 | 500 | 502 | 503 | 504 | 529))
    }

    /// The server did not understand the request.
    pub fn is_bad_request(&self) -> bool {
        matches!(self.status, Some(400 | 422))
    }
}

impl From<Failure> for ModelError {
    fn from(f: Failure) -> Self {
        f.error
    }
}

impl Http {
    pub fn new(base: BaseUrl, headers: Vec<(&'static str, String)>) -> Self {
        // A local server may load the model first, which can take minutes.
        let wait = match base.place() {
            Place::Internet => Duration::from_secs(60),
            Place::ThisComputer | Place::LocalNetwork => Duration::from_secs(180),
        };
        Self::with_timeouts(base, headers, Duration::from_secs(10), wait)
    }

    pub fn with_timeouts(
        base: BaseUrl,
        headers: Vec<(&'static str, String)>,
        connect: Duration,
        wait: Duration,
    ) -> Self {
        Self {
            agent: agent(base.place(), connect, wait),
            base,
            headers,
            bearer: None,
        }
    }

    pub fn with_bearer(mut self, bearer: Arc<dyn Bearer>) -> Self {
        self.bearer = Some(bearer);
        self
    }

    /// The same connection settings for another part of the same server.
    pub fn at(&self, base: BaseUrl) -> Self {
        Self {
            agent: self.agent.clone(),
            base,
            headers: self.headers.clone(),
            bearer: self.bearer.clone(),
        }
    }

    pub fn base(&self) -> &BaseUrl {
        &self.base
    }

    pub fn get(&self, path: &str) -> Result<Value, Failure> {
        let url = format!("{}{path}", self.base.as_str());
        self.json(self.signed(|headers| {
            let mut req = self.agent.get(&url);
            for (k, v) in headers {
                req = req.header(*k, v);
            }
            req.call()
        })?)
    }

    pub fn post(&self, path: &str, body: &Value) -> Result<Value, Failure> {
        self.json(self.send(path, body)?)
    }

    /// Posts a body that is not JSON (a form with a file in it).
    pub fn post_bytes(
        &self,
        path: &str,
        content_type: &str,
        body: &[u8],
    ) -> Result<Value, Failure> {
        let url = format!("{}{path}", self.base.as_str());
        self.json(self.signed(|headers| {
            let mut req = self.agent.post(&url).header("content-type", content_type);
            for (k, v) in headers {
                req = req.header(*k, v);
            }
            req.send(body)
        })?)
    }

    /// Posts and returns the answer as it arrives. Dropping the reader
    /// closes the connection, which stops the model.
    pub fn stream(&self, path: &str, body: &Value) -> Result<BufReader<impl Read>, Failure> {
        let resp = self.check(self.send(path, body)?)?;
        Ok(BufReader::new(resp.into_body().into_reader()))
    }

    fn send(&self, path: &str, body: &Value) -> Result<Result<Response<Body>, UreqError>, Failure> {
        let url = format!("{}{path}", self.base.as_str());
        let body = body.to_string();
        self.signed(|headers| {
            let mut req = self
                .agent
                .post(&url)
                .header("content-type", "application/json");
            for (k, v) in headers {
                req = req.header(*k, v);
            }
            req.send(body.as_str())
        })
    }

    /// Adds the headers. A sign-in gets one more chance with a new token.
    fn signed(
        &self,
        call: impl Fn(&[(&'static str, String)]) -> Result<Response<Body>, UreqError>,
    ) -> Result<Result<Response<Body>, UreqError>, Failure> {
        let Some(bearer) = &self.bearer else {
            return Ok(call(&self.headers));
        };
        let mut tries = 0;
        loop {
            let token = bearer.token().map_err(|error| Failure {
                error,
                status: None,
                field: None,
            })?;
            let mut headers = self.headers.clone();
            headers.push(("authorization", format!("Bearer {token}")));
            let result = call(&headers);
            let turned_down = result.as_ref().is_ok_and(|r| r.status().as_u16() == 401);
            if !turned_down || tries > 0 {
                return Ok(result);
            }
            tries += 1;
            bearer.forget();
        }
    }

    fn json(&self, result: Result<Response<Body>, UreqError>) -> Result<Value, Failure> {
        let resp = self.check(result)?;
        let reader = resp.into_body().into_reader().take(MAX_JSON_BODY);
        serde_json::from_reader(reader).map_err(|_| Failure {
            error: ModelError::Backend("the server's answer was not understood".into()),
            status: None,
            field: None,
        })
    }

    fn check(&self, result: Result<Response<Body>, UreqError>) -> Result<Response<Body>, Failure> {
        let resp = result.map_err(|e| Failure {
            error: self.transport_error(&e),
            status: None,
            field: None,
        })?;
        let status = resp.status().as_u16();
        if (200..300).contains(&status) {
            return Ok(resp);
        }
        let mut body = Vec::new();
        let _ = resp
            .into_body()
            .into_reader()
            .take(MAX_ERROR_BODY)
            .read_to_end(&mut body);
        Err(failure(
            status,
            &serde_json::from_slice(&body).unwrap_or_default(),
        ))
    }

    fn transport_error(&self, e: &UreqError) -> ModelError {
        match e {
            UreqError::Timeout(ureq::Timeout::Connect | ureq::Timeout::Resolve) => {
                ModelError::Unreachable(self.base.host().to_owned())
            }
            UreqError::Timeout(_) => ModelError::Timeout,
            UreqError::Io(e) => self.read_error(e),
            _ => ModelError::Unreachable(self.base.host().to_owned()),
        }
    }

    /// For errors while an answer is being read.
    pub fn read_error(&self, e: &io::Error) -> ModelError {
        // ureq wraps its own errors while a body is being read.
        let inner = e.get_ref().and_then(|e| e.downcast_ref::<UreqError>());
        if matches!(inner, Some(UreqError::Timeout(_))) {
            return ModelError::Timeout;
        }
        match e.kind() {
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => ModelError::Timeout,
            io::ErrorKind::InvalidData => {
                ModelError::Backend("the server's answer was not understood".into())
            }
            _ => ModelError::Unreachable(self.base.host().to_owned()),
        }
    }
}

/// Turns an error answer into Juvo's own words. Only fixed codes are looked
/// at, never the server's message.
fn failure(status: u16, body: &Value) -> Failure {
    let code = |name: &str| body["error"][name].as_str().unwrap_or_default();
    let too_long = code("code") == "context_length_exceeded";
    // Gemini answers a wrong key with 400 and puts the reason in a list.
    let bad_key = body["error"]["details"]
        .as_array()
        .is_some_and(|d| d.iter().any(|x| x["reason"] == "API_KEY_INVALID"));
    let of_plan = code("code").starts_with("subscription_sharing_");
    let error = match status {
        _ if of_plan => plan_error(&body["error"]),
        _ if too_long => ModelError::ContextOverflow,
        _ if bad_key => ModelError::Unauthorized,
        300..=399 => ModelError::Backend("the server tried to send Juvo elsewhere".into()),
        401 | 403 => ModelError::Unauthorized,
        404 => ModelError::UnknownModel,
        402 | 429 => ModelError::RateLimited,
        413 => ModelError::ContextOverflow,
        500..=599 => ModelError::Overloaded,
        _ => ModelError::Backend(format!("the server refused the request ({status})")),
    };
    Failure {
        error,
        status: Some(status),
        field: body["error"]["param"].as_str().map(str::to_owned),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn statuses_become_plain_reasons() {
        let e = |s| failure(s, &Value::Null).error;
        assert_eq!(e(401), ModelError::Unauthorized);
        assert_eq!(e(404), ModelError::UnknownModel);
        assert_eq!(e(429), ModelError::RateLimited);
        assert_eq!(e(402), ModelError::RateLimited);
        assert_eq!(e(529), ModelError::Overloaded);
        assert_eq!(e(413), ModelError::ContextOverflow);
        assert!(matches!(e(302), ModelError::Backend(_)));
    }

    #[test]
    fn server_text_never_gets_through() {
        let body = json!({"error": {
            "message": "bad prompt: my secret diary",
            "type": "invalid_request_error",
            "param": "temperature"
        }});
        let f = failure(400, &body);
        assert!(!format!("{f:?}").contains("diary"));
        assert_eq!(f.field.as_deref(), Some("temperature"));
        assert!(f.is_bad_request() && !f.is_brief());

        let key = json!({"error": {"details": [{"reason": "API_KEY_INVALID"}]}});
        assert_eq!(failure(400, &key).error, ModelError::Unauthorized);
        let long = json!({"error": {"code": "context_length_exceeded"}});
        assert_eq!(failure(400, &long).error, ModelError::ContextOverflow);
    }
}
