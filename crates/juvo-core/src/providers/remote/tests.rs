use super::*;
use crate::brain::model::ImageInput;
use crate::providers::anthropic::Anthropic;
use crate::providers::base_url::BaseUrl;
use crate::providers::gemini::Gemini;
use crate::providers::ollama::Ollama;
use crate::providers::openai::{Flavor, OpenAi};
use crate::providers::test_server::{Answer, Request, TestServer};
use serde_json::json;

fn model(server: &TestServer, vision: bool, api: impl Api + 'static) -> RemoteModel {
    let http = Http::new(BaseUrl::parse(&server.url).unwrap(), Vec::new());
    RemoteModel::new("m".into(), vision, http, Box::new(api)).with_retry_delay(Duration::ZERO)
}

fn openai(flavor: Flavor) -> OpenAi {
    OpenAi {
        model: "m".into(),
        flavor,
    }
}

fn request() -> GenRequest {
    let mut r = GenRequest::new("the rules", "the screen");
    r.images.push(ImageInput {
        width: 8,
        height: 8,
        rgb: vec![9; 192],
    });
    r
}

fn ask(m: &RemoteModel) -> (String, Result<GenStats, ModelError>) {
    let mut out = String::new();
    let r = m.generate(&request(), &mut |t| {
        out.push_str(t);
        ControlFlow::Continue(())
    });
    (out, r)
}

fn chat_events() -> Vec<Value> {
    vec![
        json!({"choices": [{"delta": {"role": "assistant", "content": ""}}]}),
        json!({"choices": [{"delta": {"reasoning_content": "hmm"}}]}),
        json!({"choices": [{"delta": {"content": "one "}}]}),
        json!({"choices": [{"delta": {"content": "two"}, "finish_reason": "stop"}]}),
        json!({"choices": [], "usage": {"prompt_tokens": 12, "completion_tokens": 3}}),
    ]
}

#[test]
fn openai_format() {
    let s = TestServer::start(|_| Answer::events(&chat_events()));
    let m = model(&s, true, openai(Flavor::OpenAi));
    let (text, stats) = ask(&m);
    let stats = stats.unwrap();
    assert_eq!(text, "one two");
    assert_eq!((stats.prompt_tokens, stats.output_tokens), (12, 3));
    assert!(stats.time_to_first_token.is_some());
    let r: &Request = &s.requests()[0];
    assert_eq!(
        (r.method.as_str(), r.path.as_str()),
        ("POST", "/chat/completions")
    );
    assert_eq!(r.body["messages"][0]["content"], "the rules");
    let parts = &r.body["messages"][1]["content"];
    assert!(parts[0]["image_url"]["url"]
        .as_str()
        .unwrap()
        .starts_with("data:image/jpeg;base64,/9j/"));
    assert_eq!(parts[1]["text"], "the screen");
    assert!(r.body.get("temperature").is_none());
}

#[test]
fn anthropic_format() {
    let s = TestServer::start(|_| {
        Answer::events(&[
            json!({"type": "message_start", "message": {"usage": {
                "input_tokens": 5, "cache_read_input_tokens": 100, "cache_creation_input_tokens": 0
            }}}),
            json!({"type": "content_block_start", "content_block": {"type": "thinking"}}),
            json!({"type": "content_block_delta", "delta": {"type": "thinking_delta", "thinking": "hmm"}}),
            json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": "one "}}),
            json!({"type": "ping"}),
            json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": "two"}}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 9}}),
            json!({"type": "message_stop"}),
        ])
    });
    let api = Anthropic {
        model: "claude-opus-5-5".into(),
        has_effort: true,
    };
    let (text, stats) = ask(&model(&s, true, api));
    let stats = stats.unwrap();
    assert_eq!(text, "one two");
    assert_eq!((stats.prompt_tokens, stats.output_tokens), (105, 9));
    let r = &s.requests()[0];
    assert_eq!(r.path, "/v1/messages");
    assert_eq!(
        r.body["messages"][0]["content"][0]["source"]["media_type"],
        "image/jpeg"
    );
}

#[test]
fn gemini_format() {
    let s = TestServer::start(|_| {
        Answer::events(&[
            json!({"candidates": [{"content": {"parts": [
                {"text": "hmm", "thought": true}, {"text": "one "}
            ]}}]}),
            json!({"candidates": [{"content": {"parts": [{"text": "two"}]}, "finishReason": "STOP"}],
                   "usageMetadata": {"promptTokenCount": 7, "candidatesTokenCount": 2, "thoughtsTokenCount": 4}}),
        ])
    });
    let (text, stats) = ask(&model(
        &s,
        true,
        Gemini {
            model: "gemini-4-carbon".into(),
        },
    ));
    let stats = stats.unwrap();
    assert_eq!(text, "one two");
    assert_eq!((stats.prompt_tokens, stats.output_tokens), (7, 6));
    let r = &s.requests()[0];
    assert_eq!(
        r.path,
        "/v1beta/models/gemini-4-carbon:streamGenerateContent?alt=sse"
    );
    assert_eq!(r.body["systemInstruction"]["parts"][0]["text"], "the rules");
    assert_eq!(
        r.body["contents"][0]["parts"][0]["inlineData"]["mimeType"],
        "image/jpeg"
    );
}

#[test]
fn ollama_format() {
    let s = TestServer::start(|_| {
        Answer::text(&[
            "{\"message\":{\"thinking\":\"hmm\",\"content\":\"\"},\"done\":false}\n",
            "{\"message\":{\"content\":\"one \"},\"done\":false}\n{\"message\":{\"con",
            "tent\":\"two\"},\"done\":false}\n",
            "{\"message\":{\"content\":\"\"},\"done\":true,\"prompt_eval_count\":30,\"eval_count\":4}\n",
        ])
    });
    let (text, stats) = ask(&model(&s, true, Ollama { model: "m".into() }));
    let stats = stats.unwrap();
    assert_eq!(text, "one two");
    assert_eq!((stats.prompt_tokens, stats.output_tokens), (30, 4));
    let r = &s.requests()[0];
    assert_eq!(r.path, "/api/chat");
    assert_eq!(r.body["options"]["num_ctx"], 8192);
    assert!(r.body["messages"][1]["images"][0].is_string());
}

#[test]
fn screenshots_are_never_sent_when_switched_off() {
    let s = TestServer::start(|_| Answer::events(&chat_events()));
    let m = model(&s, false, openai(Flavor::Local));
    assert!(!m.supports_vision());
    ask(&m).1.unwrap();
    let r = &s.requests()[0];
    assert_eq!(r.body["messages"][1]["content"], "the screen");
    assert!(!r.body.to_string().contains("image"));
}

#[test]
fn stopping_early_hangs_up_so_the_model_stops() {
    let s = TestServer::start(|_| {
        let many: Vec<Value> = (0..2_000)
            .map(|_| json!({"choices": [{"delta": {"content": "word "}}]}))
            .collect();
        Answer::events(&many).pause(Duration::from_millis(2))
    });
    let m = model(&s, false, openai(Flavor::Local));
    let mut pieces = 0;
    m.generate(&request(), &mut |_| {
        pieces += 1;
        ControlFlow::Break(())
    })
    .unwrap();
    assert_eq!(pieces, 1);
    for _ in 0..100 {
        if s.cut_off() == 1 {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("the connection stayed open");
}

#[test]
fn an_answer_that_breaks_off_is_an_error() {
    let s = TestServer::start(|_| Answer::events(&chat_events()[..3]));
    let (text, r) = ask(&model(&s, false, openai(Flavor::Local)));
    assert_eq!(text, "one ");
    assert_eq!(r, Err(ModelError::Unreachable("127.0.0.1".into())));
}

#[test]
fn unknown_tuning_fields_are_dropped_and_remembered() {
    let s = TestServer::start(|r| {
        if r.body.get("chat_template_kwargs").is_some() || r.body.get("stream_options").is_some() {
            Answer::json(&json!({"error": {"message": "unknown field"}})).status(400)
        } else {
            Answer::events(&chat_events())
        }
    });
    let m = model(&s, false, openai(Flavor::Local));
    assert_eq!(ask(&m).0, "one two");
    assert_eq!(ask(&m).0, "one two");
    assert_eq!(s.requests().len(), 3, "the second call knows better");
}

#[test]
fn only_the_named_field_is_dropped() {
    let s = TestServer::start(|r| {
        if r.body.get("reasoning_effort").is_some() {
            Answer::json(&json!({"error": {"param": "reasoning_effort"}})).status(400)
        } else {
            Answer::events(&chat_events())
        }
    });
    ask(&model(&s, false, openai(Flavor::OpenAi))).1.unwrap();
    let last = s.requests().pop().unwrap();
    assert!(last.body.get("stream_options").is_some());
}

#[test]
fn a_request_the_server_will_never_take_is_not_repeated() {
    let s = TestServer::start(|_| {
        Answer::json(&json!({"error": {"param": "messages", "message": "the screen"}})).status(400)
    });
    let (_, r) = ask(&model(&s, false, openai(Flavor::OpenAi)));
    let e = r.unwrap_err();
    assert!(!e.to_string().contains("the screen"));
    assert_eq!(s.requests().len(), 1);
}

#[test]
fn brief_problems_are_retried_lasting_ones_are_not() {
    let tries = Mutex::new(0);
    let s = TestServer::start(move |_| {
        let mut n = tries.lock().unwrap();
        *n += 1;
        if *n < 3 {
            Answer::text(&["busy"]).status(503)
        } else {
            Answer::events(&chat_events())
        }
    });
    assert_eq!(ask(&model(&s, false, openai(Flavor::OpenAi))).0, "one two");

    let s = TestServer::start(|_| Answer::text(&["no"]).status(401));
    let (_, r) = ask(&model(&s, false, openai(Flavor::OpenAi)));
    assert_eq!(r, Err(ModelError::Unauthorized));
    assert_eq!(s.requests().len(), 1);
}

#[test]
fn redirects_are_not_followed() {
    let other = TestServer::start(|_| Answer::events(&chat_events()));
    let target = format!("Location: {}/chat/completions", other.url);
    let s = TestServer::start(move |_| Answer::text(&[]).status(307).header(&target));
    let (_, r) = ask(&model(&s, false, openai(Flavor::OpenAi)));
    assert!(matches!(r, Err(ModelError::Backend(_))), "{r:?}");
    assert!(other.requests().is_empty(), "the prompt went elsewhere");
}

#[test]
fn refusals_and_stream_errors_are_told_apart() {
    let event = |v: Value| TestServer::start(move |_| Answer::events(std::slice::from_ref(&v)));
    let claude = || Anthropic {
        model: "claude-haiku-5-5".into(),
        has_effort: true,
    };
    let s = event(json!({"type": "message_delta", "delta": {"stop_reason": "refusal"}}));
    assert_eq!(ask(&model(&s, false, claude())).1, Err(ModelError::Refused));
    let s = event(json!({"type": "error", "error": {"type": "overloaded_error"}}));
    assert_eq!(
        ask(&model(&s, false, claude())).1,
        Err(ModelError::Overloaded)
    );
    let gemini = Gemini {
        model: "gemini-4-neon".into(),
    };
    let s = event(json!({"promptFeedback": {"blockReason": "SAFETY"}}));
    assert_eq!(ask(&model(&s, false, gemini)).1, Err(ModelError::Refused));
    let s = TestServer::start(|_| Answer::text(&["{\"error\":\"out of memory\"}\n"]));
    let r = ask(&model(&s, false, Ollama { model: "m".into() })).1;
    assert!(matches!(r, Err(ModelError::Backend(_))));
}

#[test]
fn a_server_that_is_not_there() {
    let http = Http::new(BaseUrl::parse("http://127.0.0.1:9").unwrap(), Vec::new());
    let m = RemoteModel::new("m".into(), false, http, Box::new(openai(Flavor::Local)));
    assert_eq!(ask(&m).1, Err(ModelError::Unreachable("127.0.0.1".into())));
}

#[test]
fn a_silent_server_times_out() {
    let s = TestServer::start(|_| Answer::events(&chat_events()).pause(Duration::from_secs(5)));
    let short = Duration::from_millis(200);
    let http = Http::with_timeouts(BaseUrl::parse(&s.url).unwrap(), Vec::new(), short, short);
    let m = RemoteModel::new("m".into(), false, http, Box::new(openai(Flavor::Local)));
    assert_eq!(ask(&m).1, Err(ModelError::Timeout));
}
