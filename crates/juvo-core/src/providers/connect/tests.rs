use super::*;
use crate::brain::model::Model;
use crate::platform::fake::FakePlatform;
use crate::providers::test_server::{Answer, TestServer};
use crate::settings::secrets::set_provider_key;

fn provider(kind: Kind, url: Option<&str>, model: &str) -> CloudProvider {
    CloudProvider {
        kind,
        enabled: true,
        base_url: url.map(str::to_owned),
        model: Some(model.into()),
        send_screenshots: true,
    }
}

/// No ChatGPT sign-in.
fn nobody() -> Arc<ChatGpt> {
    Arc::new(ChatGpt::new(Arc::new(FakePlatform::new())))
}

fn key() -> Secret {
    Secret::new("sk-test")
}

fn ollama_server() -> TestServer {
    TestServer::start(|r| match r.path.as_str() {
        "/api/tags" => Answer::json(&json!({"models": [
            {"name": "qwen3-vl:4b"},
            {"name": "mine:latest"},
            {"name": "gpt-oss:120b-cloud", "remote_host": "https://ollama.com:443"},
            {"name": "nomic-embed-text:latest"},
        ]})),
        "/api/show" => {
            let vision = r.body["model"] == "qwen3-vl:4b";
            let caps = if vision {
                json!(["completion", "vision"])
            } else {
                json!(["completion"])
            };
            Answer::json(&json!({"capabilities": caps}))
        }
        _ => Answer::text(&[]).status(404),
    })
}

#[test]
fn nothing_leaves_the_computer_without_permission() {
    // An address nothing listens on: reaching it would be a different error.
    for (kind, url) in [
        (Kind::Anthropic, None),
        (Kind::OpenAi, None),
        (Kind::Gemini, None),
        (
            Kind::OpenAiCompatible,
            Some("https://models.example.com/v1"),
        ),
        (Kind::Ollama, Some("http://192.168.1.77:11434")),
        (Kind::LmStudio, Some("http://studio.local:1234/v1")),
    ] {
        let p = provider(kind, url, "m");
        for r in [
            connect(&p, Some(&key()), false).map(|_| ()),
            list_models(&p, Some(&key()), false).map(|_| ()),
        ] {
            assert!(matches!(r, Err(ConnectError::CloudOff(_))), "{kind:?}");
        }
    }
}

#[test]
fn local_servers_work_with_cloud_switched_off() {
    let s = ollama_server();
    let c = connect(
        &provider(Kind::Ollama, Some(&s.url), "qwen3-vl:4b"),
        None,
        false,
    )
    .unwrap();
    assert_eq!(c.destination, Destination::LocalServer("Ollama".into()));
    assert!(c.model.supports_vision());
    assert_eq!(c.model.name(), "qwen3-vl:4b");
    let c = connect(&provider(Kind::Ollama, Some(&s.url), "mine"), None, false).unwrap();
    assert!(!c.model.supports_vision());
}

#[test]
fn ollama_cloud_models_count_as_cloud() {
    let s = ollama_server();
    let p = provider(Kind::Ollama, Some(&s.url), "gpt-oss:120b-cloud");
    let cloud = Destination::Cloud("Ollama Cloud".into());
    assert_eq!(
        connect(&p, None, false).map(|_| ()),
        Err(ConnectError::CloudOff(cloud.clone()))
    );
    assert_eq!(connect(&p, None, true).unwrap().destination, cloud);
    assert_eq!(cloud.to_string(), "→ Ollama Cloud");

    let listed = list_models(&p, None, false).unwrap();
    let names: Vec<&str> = listed.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(names, ["qwen3-vl:4b", "mine:latest", "gpt-oss:120b-cloud"]);
    assert_eq!(listed[2].destination, cloud);
    assert_eq!(
        listed[0].destination,
        Destination::LocalServer("Ollama".into())
    );
}

#[test]
fn unknown_models_are_reported() {
    let s = ollama_server();
    let r = connect(&provider(Kind::Ollama, Some(&s.url), "nope"), None, false);
    assert_eq!(
        r.map(|_| ()),
        Err(ConnectError::Model(ModelError::UnknownModel))
    );
    for bad in ["", "  ", "../admin", "a b", "x?y=1", "a#b", "a%2fb"] {
        let r = connect(&provider(Kind::Ollama, Some(&s.url), bad), None, false);
        assert!(r.is_err(), "{bad:?}");
    }
    assert_eq!(s.requests().len(), 1, "odd names never reach the server");
}

#[test]
fn claude_learns_what_the_model_can_do() {
    let s = TestServer::start(|r| match r.path.as_str() {
        "/v1/models/claude-opus-5-5" => Answer::json(&json!({"capabilities": {
            "image_input": {"supported": true},
            "effort": {"supported": true, "low": {"supported": true}}
        }})),
        "/v1/messages" => Answer::events(&[json!({"type": "message_stop"})]),
        _ => Answer::text(&[]).status(404),
    });
    let p = provider(Kind::Anthropic, Some(&s.url), "claude-opus-5-5");
    let c = connect(&p, Some(&key()), false).unwrap();
    assert!(c.model.supports_vision());
    c.model
        .generate(&crate::brain::model::GenRequest::new("s", "p"), &mut |_| {
            std::ops::ControlFlow::Continue(())
        })
        .unwrap();
    for r in s.requests() {
        assert_eq!(r.header("x-api-key"), Some("sk-test"));
        assert_eq!(r.header("anthropic-version"), Some("2026-10-21"));
        assert!(!r.path.contains("sk-test"));
    }
    let sent = s.requests().pop().unwrap();
    assert_eq!(sent.body["output_config"]["effort"], "low");
    assert_eq!(
        sent.header("anthropic-beta"),
        Some("server-side-fallback-2026-07-01")
    );
}

#[test]
fn each_provider_gets_its_key_in_a_header() {
    for (kind, header, value, model) in [
        (
            Kind::OpenAi,
            "authorization",
            "Bearer sk-test",
            "gpt-6-luna",
        ),
        (Kind::Gemini, "x-goog-api-key", "sk-test", "gemini-4-carbon"),
        (
            Kind::OpenAiCompatible,
            "authorization",
            "Bearer sk-test",
            "m",
        ),
    ] {
        let s = TestServer::start(|_| Answer::json(&json!({"data": []})));
        connect(&provider(kind, Some(&s.url), model), Some(&key()), false).unwrap();
        let r = &s.requests()[0];
        assert_eq!(r.header(header), Some(value), "{kind:?}");
        assert!(!r.path.contains("sk-test"));
    }
}

#[test]
fn cloud_services_need_a_key() {
    for kind in [Kind::Anthropic, Kind::OpenAi, Kind::Gemini] {
        for k in [None, Some(Secret::new("  "))] {
            let r = connect(&provider(kind, None, "m"), k.as_ref(), true);
            assert_eq!(r.map(|_| ()), Err(ConnectError::NoKey));
        }
    }
}

#[test]
fn a_custom_address_is_not_shown_under_a_trusted_name() {
    let p = provider(Kind::Anthropic, Some("https://proxy.example.com"), "m");
    let Err(ConnectError::CloudOff(d)) = connect(&p, Some(&key()), false) else {
        panic!("must ask first")
    };
    assert_eq!(d.to_string(), "→ proxy.example.com");
}

#[test]
fn lm_studio_lists_chat_models_old_and_new() {
    let new = TestServer::start(|r| match r.path.as_str() {
        "/api/v1/models" => Answer::json(&json!({"models": [
            {"type": "llm", "key": "google/gemma", "display_name": "Gemma",
             "capabilities": {"vision": true}},
            {"type": "embedding", "key": "nomic", "display_name": "Nomic"},
        ]})),
        _ => Answer::text(&[]).status(404),
    });
    let url = format!("{}/v1", new.url);
    let p = provider(Kind::LmStudio, Some(&url), "google/gemma");
    let models = list_models(&p, None, false).unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(
        (models[0].name.as_str(), models[0].vision),
        ("Gemma", Some(true))
    );
    assert!(connect(&p, None, false).unwrap().model.supports_vision());

    let old = TestServer::start(|r| match r.path.as_str() {
        "/api/v0/models" => Answer::json(&json!({"data": [
            {"id": "qwen-vl", "type": "vlm"}, {"id": "nomic", "type": "embeddings"},
        ]})),
        _ => Answer::text(&[]).status(404),
    });
    let url = format!("{}/v1", old.url);
    let models = list_models(&provider(Kind::LmStudio, Some(&url), "x"), None, false).unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].vision, Some(true));
}

#[test]
fn cloud_lists_leave_out_models_that_cannot_chat() {
    let s = TestServer::start(|r| {
        if r.path.starts_with("/v1beta") {
            Answer::json(&json!({"models": [
                {"name": "models/gemini-4-carbon", "displayName": "Gemini 4 Carbon",
                 "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/embedding-1", "supportedGenerationMethods": ["embedContent"]},
            ]}))
        } else {
            Answer::json(&json!({"data": [
                {"id": "gpt-6-luna"}, {"id": "text-embedding-3-small"},
                {"id": "gpt-realtime"}, {"id": "whisper-1"},
            ]}))
        }
    });
    let ids = |kind| -> Vec<String> {
        list_models(&provider(kind, Some(&s.url), "x"), Some(&key()), false)
            .unwrap()
            .into_iter()
            .map(|m| m.id)
            .collect()
    };
    assert_eq!(ids(Kind::OpenAi), ["gpt-6-luna"]);
    assert_eq!(ids(Kind::Gemini), ["gemini-4-carbon"]);
}

#[test]
fn the_chosen_planner_is_used_or_reported_never_replaced() {
    let s = ollama_server();
    let keys = FakePlatform::new();
    let mut settings = Settings::default();
    assert!(connect_planner(&settings, &keys, &nobody())
        .unwrap()
        .is_none());

    let p = provider(Kind::Ollama, Some(&s.url), "mine");
    settings.models.planner = Some(p.id());
    settings.cloud.providers = vec![p];
    let c = connect_planner(&settings, &keys, &nobody())
        .unwrap()
        .unwrap();
    assert_eq!(c.model.name(), "mine");

    settings.cloud.providers[0].enabled = false;
    assert_eq!(
        connect_planner(&settings, &keys, &nobody()).map(|_| ()),
        Err(ConnectError::Off)
    );
}

#[test]
fn the_planner_key_comes_from_the_keychain() {
    let s = TestServer::start(|_| Answer::json(&json!({"data": []})));
    let keys = FakePlatform::new();
    let p = provider(Kind::OpenAiCompatible, Some(&s.url), "m");
    set_provider_key(&keys, &p, &Secret::new("from-keychain")).unwrap();
    let mut settings = Settings::default();
    settings.models.planner = Some(p.id());
    settings.cloud.providers = vec![p];
    connect_planner(&settings, &keys, &nobody())
        .unwrap()
        .unwrap();
    assert_eq!(
        s.requests()[0].header("authorization"),
        Some("Bearer from-keychain")
    );
}
