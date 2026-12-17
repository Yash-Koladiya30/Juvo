use super::*;
use crate::providers::test_server::{Answer, TestServer};
use serde_json::json;

fn at(kind: Kind, url: &str) -> Candidate {
    Candidate {
        name: "Test",
        kind,
        url: Box::leak(url.to_owned().into_boxed_str()),
        is_default: kind != Kind::OpenAiCompatible,
    }
}

#[test]
fn finds_servers_and_offers_them_switched_off() {
    let ollama = TestServer::start(|_| Answer::json(&json!({"models": [{"name": "qwen:4b"}]})));
    let jan = TestServer::start(|_| Answer::json(&json!({"data": [{"id": "jan-v3"}]})));
    let found = find(&[
        at(Kind::Ollama, &ollama.url),
        at(Kind::OpenAiCompatible, &jan.url),
        at(Kind::OpenAiCompatible, "http://127.0.0.1:9"),
    ]);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].models[0].id, "qwen:4b");
    assert_eq!(found[0].provider.base_url, None);
    assert_eq!(
        found[1].provider.base_url.as_deref(),
        Some(jan.url.as_str())
    );
    assert!(found.iter().all(|f| !f.provider.enabled && !f.needs_key));
    // Only the question what is there, and nothing about the user.
    for r in ollama.requests().iter().chain(&jan.requests()) {
        assert_eq!(r.method, "GET");
        assert!(r.header("authorization").is_none());
    }
}

#[test]
fn a_locked_server_asks_for_its_key() {
    let s = TestServer::start(|_| Answer::text(&[]).status(401));
    let found = find(&[at(Kind::OpenAiCompatible, &s.url)]);
    assert!(found[0].needs_key);
}

#[test]
fn other_programs_on_these_ports_are_ignored() {
    let page = TestServer::start(|_| Answer::text(&["<html>my project</html>"]));
    let api = TestServer::start(|_| Answer::json(&json!({"status": "ok"})));
    let missing = TestServer::start(|_| Answer::text(&[]).status(404));
    for s in [&page, &api, &missing] {
        assert_eq!(find(&[at(Kind::OpenAiCompatible, &s.url)]), vec![]);
    }
}

#[test]
fn a_slow_program_does_not_hold_up_the_search() {
    let s = TestServer::start(|_| {
        std::thread::sleep(Duration::from_secs(5));
        Answer::text(&[])
    });
    let start = std::time::Instant::now();
    assert!(find(&[at(Kind::Ollama, &s.url)]).is_empty());
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[test]
fn every_candidate_is_on_this_computer() {
    for c in CANDIDATES {
        let base = BaseUrl::parse(c.url).unwrap();
        assert_eq!(
            base.place(),
            crate::providers::base_url::Place::ThisComputer
        );
    }
}
