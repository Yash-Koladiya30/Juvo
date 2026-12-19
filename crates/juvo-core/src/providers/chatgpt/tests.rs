use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;

use base64::prelude::{Engine, BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD};
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::*;
use crate::brain::model::GenRequest;
use crate::platform::fake::FakePlatform;
use crate::providers::test_server::{Answer, Request, TestServer};
use crate::providers::{connect_chatgpt, list_chatgpt_models, ConnectError};
use crate::settings::{CloudProvider, CloudProviderKind};
use crate::stop::StopToken;

mod keys;

const ISSUER: &str = "https://auth.openai.test";
const ALL: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";

/// What the stand-in for OpenAI does. Tests change single fields.
#[derive(Clone)]
struct OpenAi {
    subject: &'static str,
    scope: &'static str,
    /// The token answer says what was allowed.
    scope_in_token: bool,
    signing_key: &'static str,
    audience: Option<&'static str>,
    issuer: &'static str,
    nonce: Option<&'static str>,
    expires_in: i64,
    /// Lifetime of access tokens.
    lifetime: u64,
    /// Answer to a renewal, if not a new token.
    refuse_refresh: Option<(u16, &'static str)>,
}

impl Default for OpenAi {
    fn default() -> Self {
        Self {
            subject: "user-1",
            scope: ALL,
            scope_in_token: true,
            signing_key: keys::SIGNING,
            audience: None,
            issuer: ISSUER,
            nonce: None,
            expires_in: 600,
            lifetime: 3600,
            refuse_refresh: None,
        }
    }
}

struct Rig {
    server: Arc<TestServer>,
    keychain: FakePlatform,
    openai: Arc<Mutex<OpenAi>>,
    /// The nonce of the sign-in in progress; OpenAI knows it from the page.
    nonce: Arc<Mutex<String>>,
    gpt: Arc<ChatGpt>,
}

fn now() -> i64 {
    let t = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    t.unwrap().as_secs() as i64
}

fn sign(o: &OpenAi, client: &str, nonce: &str) -> String {
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some("k1".into());
    let der = BASE64_STANDARD.decode(o.signing_key).unwrap();
    let claims = json!({
        "sub": o.subject,
        "email": "asha@example.com",
        "iss": o.issuer,
        "aud": o.audience.unwrap_or(client),
        "exp": now() + o.expires_in,
        "nonce": o.nonce.unwrap_or(nonce),
    });
    encode(&header, &claims, &EncodingKey::from_rsa_der(&der)).unwrap()
}

fn rig() -> Rig {
    let openai = Arc::new(Mutex::new(OpenAi::default()));
    let nonce = Arc::new(Mutex::new(String::new()));
    let issued = Mutex::new(0);
    let (o, n) = (openai.clone(), nonce.clone());
    let server = Arc::new(TestServer::start(move |r| {
        let o = o.lock().unwrap().clone();
        match r.path.as_str() {
            "/token" => {
                if let (Some(_), Some((status, code))) =
                    (r.field("refresh_token"), o.refuse_refresh)
                {
                    return Answer::json(&json!({"error": code})).status(status);
                }
                let mut i = issued.lock().unwrap();
                *i += 1;
                let client = r.field("client_id").unwrap_or_default();
                let mut answer = json!({
                    "access_token": format!("access-{i}"),
                    "refresh_token": format!("refresh-{i}"),
                    "id_token": sign(&o, &client, &n.lock().unwrap()),
                    "token_type": "Bearer",
                    "expires_in": o.lifetime,
                });
                if o.scope_in_token {
                    answer["scope"] = json!(o.scope);
                }
                Answer::json(&answer)
            }
            "/keys" => Answer::json(&json!({"keys": [{
                "kty": "RSA", "kid": "k1", "use": "sig", "alg": "RS256",
                "n": keys::SIGNING_N, "e": "AQAB"
            }]})),
            "/revoke" => Answer::text(&[]),
            "/v1/models" => Answer::json(&json!({"models": [
                {"slug": "gpt-6-luna", "display_name": "GPT-6 Luna", "visibility": "list"},
                {"slug": "internal", "display_name": "x", "visibility": "hide"},
            ]})),
            "/v1/responses" => Answer::events(&[
                json!({"type": "response.created", "response": {}}),
                json!({"type": "response.output_text.delta", "delta": "one "}),
                json!({"type": "response.output_text.delta", "delta": "two"}),
                json!({"type": "response.completed", "response": {
                    "usage": {"input_tokens": 20, "output_tokens": 5}}}),
            ]),
            _ => Answer::text(&[]).status(404),
        }
    }));
    let keychain = FakePlatform::new();
    let gpt = Arc::new(ChatGpt::with_endpoints(
        Arc::new(keychain.clone()),
        endpoints(&server.url),
    ));
    Rig {
        server,
        keychain,
        openai,
        nonce,
        gpt,
    }
}

fn endpoints(url: &str) -> Endpoints {
    Endpoints {
        issuer: ISSUER.into(),
        authorize: "https://auth.openai.test/authorize".into(),
        token: format!("{url}/token"),
        revoke: format!("{url}/revoke"),
        keys: format!("{url}/keys"),
        api: format!("{url}/v1"),
    }
}

type Params = HashMap<String, String>;

fn params(url: &str) -> Params {
    let query = url.split_once('?').unwrap().1;
    form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect()
}

fn visit(redirect: &str, query: &str) -> String {
    let (host, path) = redirect
        .strip_prefix("http://")
        .unwrap()
        .split_once('/')
        .unwrap();
    let mut s = TcpStream::connect(host).unwrap();
    write!(s, "GET /{path}{query} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
    let mut text = String::new();
    let _ = s.read_to_string(&mut text);
    text
}

impl Rig {
    /// Signs in with a browser that answers with what `answer` returns.
    fn sign_in_with(
        &self,
        other_account: bool,
        answer: impl FnOnce(&Params) -> String + Send,
    ) -> (Params, Result<Account, SignInError>) {
        let pending = self.gpt.begin_sign_in(other_account).unwrap();
        let p = params(pending.url());
        self.nonce.lock().unwrap().clone_from(&p["nonce"]);
        let result = std::thread::scope(|s| {
            let browser = s.spawn(|| visit(&p["redirect_uri"], &answer(&p)));
            let result = pending.finish(&StopToken::new(), Duration::from_secs(10));
            assert!(browser.join().unwrap().contains("close this page"));
            result
        });
        (p, result)
    }

    fn sign_in(&self) -> (Params, Result<Account, SignInError>) {
        self.sign_in_with(false, |p| {
            if p["client_id"] == "dynamic_agent_client" {
                format!("?code=c0de&state={}&client_id=oaiapp_1", p["state"])
            } else {
                format!("?code=c0de&state={}", p["state"])
            }
        })
    }

    fn token_requests(&self) -> Vec<Request> {
        let mut r = self.server.requests();
        r.retain(|r| r.path == "/token");
        r
    }

    fn saved(&self) -> Value {
        let text = vault::load(&self.keychain, ENTRY).unwrap().unwrap();
        serde_json::from_str(text.expose()).unwrap()
    }

    /// As after a restart: only the keychain remains.
    fn restarted(&self) -> Arc<ChatGpt> {
        Arc::new(ChatGpt::with_endpoints(
            Arc::new(self.keychain.clone()),
            endpoints(&self.server.url),
        ))
    }
}

fn provider(model: &str) -> CloudProvider {
    CloudProvider {
        kind: CloudProviderKind::ChatGpt,
        enabled: true,
        base_url: None,
        model: Some(model.into()),
        send_screenshots: true,
    }
}

#[test]
fn first_sign_in() {
    let r = rig();
    assert_eq!(r.gpt.account().unwrap(), None);
    let (page, result) = r.sign_in();
    let account = result.unwrap();
    assert_eq!(account.email.as_deref(), Some("asha@example.com"));

    assert_eq!(page["client_id"], "dynamic_agent_client");
    assert_eq!(page["agent_name_hint"], "Juvo");
    assert_eq!(page["scope"], ALL);
    assert_eq!(page["resource"], "https://api.openai.com/v1");
    assert!(page["ext_agent_host_id"].starts_with("urn:uuid:"));
    assert!(page["redirect_uri"].starts_with("http://127.0.0.1:"));
    assert!(page["redirect_uri"].ends_with("/auth/callback"));

    let exchange = &r.token_requests()[0];
    assert_eq!(exchange.field("client_id").unwrap(), "oaiapp_1");
    assert_eq!(
        exchange.field("redirect_uri").unwrap(),
        page["redirect_uri"]
    );
    let verifier = exchange.field("code_verifier").unwrap();
    assert!((43..=128).contains(&verifier.len()));
    assert_eq!(
        BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())),
        page["code_challenge"]
    );
    assert_eq!(r.saved()["refresh_token"], "refresh-1");
    assert!(r.restarted().account().unwrap().unwrap().signed_in);
}

#[test]
fn the_account_is_known_without_the_keychain_only_once_read() {
    let r = rig();
    // Nothing read yet: unknown, and asking does not read.
    assert_eq!(r.gpt.known_account(), None);
    let (_, result) = r.sign_in();
    result.unwrap();
    // A sign-in this run is known.
    let known = r.gpt.known_account().unwrap().unwrap();
    assert!(known.signed_in);
    // A new run knows nothing until the keychain is read on purpose.
    let again = r.restarted();
    assert_eq!(again.known_account(), None);
    assert!(again.account().unwrap().unwrap().signed_in);
    assert!(again.known_account().unwrap().unwrap().signed_in);
}

#[test]
fn every_attempt_uses_fresh_secrets() {
    let r = rig();
    let a = params(r.gpt.begin_sign_in(false).unwrap().url());
    let b = params(r.gpt.begin_sign_in(false).unwrap().url());
    for k in ["state", "nonce", "code_challenge"] {
        assert_ne!(a[k], b[k], "{k}");
    }
    assert_eq!(a["ext_agent_host_id"], b["ext_agent_host_id"]);
}

#[test]
fn forged_or_misdirected_identities_are_refused() {
    type Change = fn(&mut OpenAi);
    let changes: [(&str, Change); 6] = [
        ("signed by someone else", |o| o.signing_key = keys::OTHER),
        ("for another app", |o| o.audience = Some("other-app")),
        ("from another issuer", |o| o.issuer = "https://evil.test"),
        ("from another attempt", |o| o.nonce = Some("old")),
        ("expired", |o| o.expires_in = -600),
        ("nobody", |o| o.subject = ""),
    ];
    for (what, change) in changes {
        let r = rig();
        change(&mut r.openai.lock().unwrap());
        assert_eq!(r.sign_in().1, Err(SignInError::NotVerified), "{what}");
        assert!(r.saved()["refresh_token"].is_null(), "{what}");
        assert_eq!(r.gpt.account().unwrap(), None, "{what}");
    }
}

#[test]
fn a_token_cannot_choose_how_it_is_checked() {
    let keys: jsonwebtoken::jwk::JwkSet = serde_json::from_value(json!({"keys": [{
        "kty": "RSA", "kid": "k1", "n": keys::SIGNING_N, "e": "AQAB"
    }]}))
    .unwrap();
    let claims = json!({"sub": "x", "iss": ISSUER, "aud": "app", "nonce": "n", "exp": now() + 600});
    let part = |v: &Value| BASE64_URL_SAFE_NO_PAD.encode(v.to_string());
    // Signed with the public key as if it were a shared password.
    let mut header = Header::new(Algorithm::HS256);
    header.kid = Some("k1".into());
    let shared = EncodingKey::from_secret(keys::SIGNING_N.as_bytes());
    let confused = encode(&header, &claims, &shared).unwrap();
    let unsigned = format!(
        "{}.{}.",
        part(&json!({"alg": "none", "kid": "k1"})),
        part(&claims)
    );
    for token in [confused.as_str(), &unsigned, "", "a.b.c"] {
        assert!(id_token::verify(token, &keys, ISSUER, "app", "n").is_err());
    }
}

#[test]
fn strangers_at_the_door_do_not_end_the_wait() {
    let r = rig();
    let (_, result) = r.sign_in_with(false, |p| {
        let root = p["redirect_uri"].replace("/auth/callback", "/favicon.ico");
        assert!(visit(&root, "").contains("404"));
        for q in [
            "?code=evil&state=guess&client_id=oaiapp_9",
            "?error=access_denied&state=guess",
            "",
        ] {
            assert!(visit(&p["redirect_uri"], q).contains("404"), "{q}");
        }
        let wrong_issuer = format!("?code=x&state={}&iss=https://evil.test", p["state"]);
        assert!(visit(&p["redirect_uri"], &wrong_issuer).contains("404"));
        format!(
            "?code=c0de&state={}&client_id=oaiapp_1&iss={ISSUER}",
            p["state"]
        )
    });
    assert!(result.unwrap().signed_in);
    assert_eq!(r.token_requests().len(), 1);
}

#[test]
fn the_page_can_say_what_was_allowed_when_the_token_answer_does_not() {
    let with_scope = |p: &Params| {
        format!(
            "?code=c0de&state={}&client_id=oaiapp_1&scope={}",
            p["state"],
            ALL.replace(' ', "+")
        )
    };
    let r = rig();
    r.openai.lock().unwrap().scope_in_token = false;
    assert!(r.sign_in_with(false, with_scope).1.unwrap().signed_in);
    assert!(r.saved()["refresh_token"].is_string());

    // With neither answer saying so, nothing was allowed.
    let r = rig();
    r.openai.lock().unwrap().scope_in_token = false;
    assert_eq!(r.sign_in().1, Err(SignInError::Declined));
    assert!(r.saved()["refresh_token"].is_null());
}

#[test]
fn saying_no_is_respected_and_can_be_changed_later() {
    let r = rig();
    let no = |p: &Params| format!("?error=access_denied&state={}", p["state"]);
    assert_eq!(r.sign_in_with(false, no).1, Err(SignInError::Declined));
    assert!(r.token_requests().is_empty());

    // Signed in, but without permission to use the plan.
    r.openai.lock().unwrap().scope = "openid profile email";
    assert_eq!(r.sign_in().1, Err(SignInError::Declined));
    assert!(!r.gpt.account().unwrap().unwrap().signed_in);
    assert!(r.saved()["refresh_token"].is_null());

    r.openai.lock().unwrap().scope = ALL;
    let (page, result) = r.sign_in();
    assert_eq!(page["prompt"], "consent");
    assert!(result.unwrap().signed_in);
    let (page, _) = r.sign_in();
    assert!(!page.contains_key("prompt"), "not at every sign-in");
}

#[test]
fn coming_back_reuses_the_registration() {
    let r = rig();
    r.sign_in().1.unwrap();
    let (page, result) = r.sign_in();
    result.unwrap();
    assert_eq!(page["client_id"], "oaiapp_1");
    assert_eq!(page["login_hint"], "asha@example.com");
    assert!(!page.contains_key("agent_name_hint"));

    r.openai.lock().unwrap().subject = "user-2";
    assert_eq!(r.sign_in().1, Err(SignInError::OtherAccount));
    assert_eq!(r.saved()["subject"], "user-1");

    let (_, swapped) = r.sign_in_with(false, |p| {
        format!("?code=c&state={}&client_id=oaiapp_666", p["state"])
    });
    assert_eq!(swapped, Err(SignInError::NotVerified));
}

#[test]
fn switching_accounts_ends_the_old_sign_in() {
    let r = rig();
    r.sign_in().1.unwrap();
    r.openai.lock().unwrap().subject = "user-2";
    let (page, result) = r.sign_in_with(true, |p| {
        format!("?code=c&state={}&client_id=oaiapp_2", p["state"])
    });
    result.unwrap();
    assert_eq!(page["client_id"], "dynamic_agent_client");
    assert_eq!(r.saved()["client_id"], "oaiapp_2");
    let revoked = r
        .server
        .requests()
        .into_iter()
        .find(|r| r.path == "/revoke");
    assert_eq!(revoked.unwrap().field("token").unwrap(), "refresh-1");
}

#[test]
fn the_wait_ends_by_itself_or_on_stop() {
    let r = rig();
    let pending = r.gpt.begin_sign_in(false).unwrap();
    let short = Duration::from_millis(50);
    assert_eq!(
        pending.finish(&StopToken::new(), short),
        Err(SignInError::TimedOut)
    );
    let stop = StopToken::new();
    stop.stop();
    let pending = r.gpt.begin_sign_in(false).unwrap();
    assert_eq!(
        pending.finish(&stop, Duration::from_secs(60)),
        Err(SignInError::Cancelled)
    );
}

#[test]
fn tokens_are_renewed_before_they_end_and_never_reused() {
    let r = rig();
    r.sign_in().1.unwrap();
    assert_eq!(r.gpt.access_token().unwrap(), "access-1");
    let gpt = r.restarted();
    assert_eq!(gpt.access_token().unwrap(), "access-2");
    assert_eq!(gpt.access_token().unwrap(), "access-2", "still good");
    let renewal = &r.token_requests()[1];
    assert_eq!(renewal.field("refresh_token").unwrap(), "refresh-1");
    assert_eq!(renewal.field("client_id").unwrap(), "oaiapp_1");
    assert_eq!(r.saved()["refresh_token"], "refresh-2");

    // A token about to end is not used any more.
    r.openai.lock().unwrap().lifetime = 60;
    let gpt = r.restarted();
    assert_eq!(gpt.access_token().unwrap(), "access-3");
    assert_eq!(gpt.access_token().unwrap(), "access-4");
}

#[test]
fn only_a_real_end_signs_the_user_out() {
    let r = rig();
    r.sign_in().1.unwrap();
    r.openai.lock().unwrap().refuse_refresh = Some((503, "busy"));
    let gpt = r.restarted();
    assert!(matches!(
        gpt.access_token(),
        Err(ModelError::Unreachable(_))
    ));
    assert_eq!(r.saved()["refresh_token"], "refresh-1");

    r.openai.lock().unwrap().refuse_refresh = Some((400, "refresh_token_reused"));
    assert_eq!(gpt.access_token(), Err(ModelError::SignedOut));
    assert!(r.saved()["refresh_token"].is_null());
    let account = gpt.account().unwrap().unwrap();
    assert!(!account.signed_in);
    assert!(account.email.is_some(), "offered again next time");
}

#[test]
fn signing_out_ends_it_at_openai_too() {
    let r = rig();
    r.sign_in().1.unwrap();
    assert!(r.gpt.sign_out().unwrap().confirmed);
    let last = r.server.requests().pop().unwrap();
    assert_eq!(last.path, "/revoke");
    assert_eq!(last.field("token").unwrap(), "refresh-1");
    assert_eq!(r.gpt.access_token(), Err(ModelError::SignedOut));
    assert_eq!(r.saved()["client_id"], "oaiapp_1");
    assert!(r.saved()["refresh_token"].is_null());
}

#[test]
fn planning_with_the_plan() {
    let r = rig();
    r.sign_in().1.unwrap();
    let c = connect_chatgpt(&provider("gpt-6-luna"), &r.gpt, true).unwrap();
    assert_eq!(c.destination.to_string(), "→ your ChatGPT plan");
    let mut text = String::new();
    let stats = c
        .model
        .generate(&GenRequest::new("the rules", "the screen"), &mut |t| {
            text.push_str(t);
            std::ops::ControlFlow::Continue(())
        })
        .unwrap();
    assert_eq!(text, "one two");
    assert_eq!((stats.prompt_tokens, stats.output_tokens), (20, 5));
    let sent = r.server.requests().pop().unwrap();
    assert_eq!(sent.header("authorization"), Some("Bearer access-1"));
    assert_eq!(sent.body["instructions"], "the rules");
    assert_eq!(sent.body["store"], false);
    assert_eq!(sent.body["stream"], true);
    // OpenAI refuses these for plan use.
    for f in ["max_output_tokens", "temperature", "user", "metadata"] {
        assert!(sent.body.get(f).is_none(), "{f}");
    }
    let names: Vec<String> = list_chatgpt_models(&provider("x"), &r.gpt, true)
        .unwrap()
        .into_iter()
        .map(|m| m.name)
        .collect();
    assert_eq!(names, ["GPT-6 Luna"]);
}

#[test]
fn the_plan_follows_the_same_rules_as_other_clouds() {
    let r = rig();
    let p = provider("gpt-6-luna");
    let error = |p: &CloudProvider, cloud| connect_chatgpt(p, &r.gpt, cloud).err().unwrap();
    assert!(matches!(error(&p, false), ConnectError::CloudOff(_)));
    assert_eq!(error(&p, true), ConnectError::NotSignedIn);
    r.sign_in().1.unwrap();
    let before = r.server.requests().len();
    assert!(matches!(error(&p, false), ConnectError::CloudOff(_)));
    let moved = CloudProvider {
        base_url: Some("https://evil.example.com/v1".into()),
        ..p
    };
    assert!(matches!(error(&moved, true), ConnectError::Address(_)));
    assert_eq!(r.server.requests().len(), before, "nothing was sent");
    assert_eq!(
        error(&provider("internal"), true),
        ConnectError::Model(ModelError::UnknownModel)
    );
}

#[test]
fn a_token_that_was_turned_down_is_renewed_once() {
    let r = rig();
    r.sign_in().1.unwrap();
    // Says no to the first token only, as after a change of plan.
    let picky = TestServer::start(|q| {
        if q.header("authorization") == Some("Bearer access-1") {
            Answer::json(&json!({"detail": "no"})).status(401)
        } else {
            Answer::json(&json!({"models": []}))
        }
    });
    let mut e = endpoints(&r.server.url);
    e.api.clone_from(&picky.url);
    r.gpt.state().access = None;
    let gpt = Arc::new(ChatGpt::with_endpoints(Arc::new(r.keychain.clone()), e));
    gpt.loaded().unwrap().access = Some(Access {
        token: "access-1".into(),
        until: SystemTime::now() + Duration::from_secs(3600),
    });
    assert_eq!(list_chatgpt_models(&provider("x"), &gpt, true), Ok(vec![]));
    assert_eq!(picky.requests().len(), 2);
}

#[test]
fn limits_are_explained() {
    use crate::providers::responses::plan_error;
    let e = |code: &str| plan_error(&json!({"code": code, "message": "secret"}));
    assert_eq!(
        e("subscription_sharing_usage_limit_exceeded"),
        ModelError::RateLimited
    );
    assert_eq!(
        e("subscription_sharing_user_not_eligible"),
        ModelError::PlanUnavailable
    );
    assert!(!e("something_new").to_string().contains("secret"));
}

#[test]
fn a_refused_keychain_read_is_not_asked_again_at_every_look() {
    use crate::platform::{PlatformError, PlatformResult, Secret, SecretStore};
    use std::sync::atomic::{AtomicUsize, Ordering};
    /// A keychain that refuses, as macOS does when the user says no.
    struct Refusing(AtomicUsize);
    impl SecretStore for Refusing {
        fn get_secret(&self, _: &str) -> PlatformResult<Option<Secret>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(PlatformError::Os("keychain error".into()))
        }
        fn set_secret(&self, _: &str, _: &Secret) -> PlatformResult<()> {
            Ok(())
        }
        fn delete_secret(&self, _: &str) -> PlatformResult<()> {
            Ok(())
        }
    }
    let store = Arc::new(Refusing(AtomicUsize::new(0)));
    let gpt = ChatGpt::new(store.clone());
    assert!(gpt.account().is_err(), "the first look says what happened");
    for _ in 0..5 {
        assert_eq!(gpt.account().unwrap(), None);
    }
    assert_eq!(
        store.0.load(Ordering::SeqCst),
        1,
        "asked once, not at every look"
    );
}
