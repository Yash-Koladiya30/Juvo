//! Codex app-server stood in for by a thread that answers in the shapes
//! OpenAI's documentation gives, over in-memory pipes.

use std::io::{Read, Write};
use std::ops::ControlFlow;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use super::*;
use crate::brain::model::{GenRequest, ImageInput, Model, ModelError};
use crate::stop::StopToken;

/// One end of an in-memory pipe.
struct PipeOut(Sender<Vec<u8>>);
impl Write for PipeOut {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .send(buf.to_vec())
            .map_err(|_| std::io::ErrorKind::BrokenPipe)?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct PipeIn {
    rx: Receiver<Vec<u8>>,
    left: Vec<u8>,
}
impl Read for PipeIn {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.left.is_empty() {
            match self.rx.recv() {
                Ok(bytes) => self.left = bytes,
                Err(_) => return Ok(0),
            }
        }
        let n = buf.len().min(self.left.len());
        buf[..n].copy_from_slice(&self.left[..n]);
        self.left.drain(..n);
        Ok(n)
    }
}

fn pipe() -> (PipeOut, PipeIn) {
    let (tx, rx) = mpsc::channel();
    (
        PipeOut(tx),
        PipeIn {
            rx,
            left: Vec::new(),
        },
    )
}

/// How the stand-in behaves.
#[derive(Clone)]
struct Script {
    account: Value,
    /// The answer, in the pieces Codex streams it in.
    pieces: Vec<&'static str>,
    /// Ask to run a command during the turn.
    asks_approval: bool,
    /// How the turn ends.
    end: Value,
    /// Refuse an unknown "ephemeral" parameter, as an older Codex might.
    strict_threads: bool,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            account: json!({ "account": null, "requiresOpenaiAuth": true }),
            pieces: vec!["{\"act\":\"open\",", "\"app\":\"Calculator\"}\n"],
            asks_approval: false,
            end: json!({ "status": "completed", "error": null }),
            strict_threads: false,
        }
    }
}

/// Every message Juvo sent, in order.
type Seen = Arc<Mutex<Vec<Value>>>;

fn stand_in(script: Script) -> (Codex, Seen) {
    let (to_server, from_juvo) = pipe();
    let (to_juvo, from_server) = pipe();
    let seen: Seen = Arc::default();
    let log = seen.clone();
    std::thread::spawn(move || serve(script, from_juvo, to_juvo, &log));
    let codex = Codex::over(Box::new(to_server), Box::new(from_server)).unwrap();
    (codex, seen)
}

fn serve(script: Script, input: PipeIn, mut out: PipeOut, seen: &Seen) {
    use std::io::BufRead;
    let mut send = |v: Value| {
        let mut line = serde_json::to_vec(&v).unwrap();
        line.push(b'\n');
        let _ = out.write_all(&line);
    };
    for line in std::io::BufReader::new(input).lines() {
        let Ok(line) = line else { return };
        let m: Value = serde_json::from_str(&line).unwrap();
        seen.lock().unwrap().push(m.clone());
        let id = m["id"].clone();
        let reply = |result: Value| json!({ "id": id, "result": result });
        match m["method"].as_str() {
            Some("initialize") => send(reply(json!({ "userAgent": "codex/test" }))),
            Some("account/read") => send(reply(script.account.clone())),
            Some("model/list") => send(reply(json!({ "data": [
                { "id": "m1", "model": "gpt-sol", "displayName": "GPT Sol", "hidden": false,
                  "isDefault": true, "inputModalities": ["text", "image"] },
                { "id": "m2", "model": "gpt-luna-mini", "displayName": "GPT Luna mini",
                  "hidden": false, "inputModalities": ["text"] },
                { "id": "m3", "model": "internal", "hidden": true },
            ], "nextCursor": null }))),
            Some("account/login/start") => {
                send(reply(json!({ "type": "chatgpt", "loginId": "L1",
                    "authUrl": "https://auth.openai.test/authorize?x=1" })));
                send(json!({ "method": "account/login/completed",
                    "params": { "loginId": "L1", "success": true, "error": null } }));
            }
            Some("thread/start")
                if script.strict_threads && m["params"].get("ephemeral").is_some() =>
            {
                send(
                    json!({ "id": id, "error": { "code": -32602, "message": "unknown field `ephemeral`" } }),
                );
            }
            Some("thread/start") => send(reply(json!({ "thread": { "id": "thr_1" } }))),
            Some("turn/start") => {
                send(reply(
                    json!({ "turn": { "id": "turn_1", "status": "inProgress" } }),
                ));
                if script.asks_approval {
                    send(
                        json!({ "id": 900, "method": "item/commandExecution/requestApproval",
                        "params": { "threadId": "thr_1", "command": "ls ~" } }),
                    );
                }
                for piece in &script.pieces {
                    send(json!({ "method": "item/agentMessage/delta",
                        "params": { "threadId": "thr_1", "turnId": "turn_1", "delta": piece } }));
                }
                send(json!({ "method": "turn/completed",
                    "params": { "turn": { "id": "turn_1", "status": script.end["status"],
                        "error": script.end["error"] } } }));
            }
            Some("turn/interrupt") | Some("thread/delete") | Some("account/login/cancel") => {
                send(reply(json!({})))
            }
            Some(_) if !id.is_null() => send(json!({ "id": id, "error": { "code": -32601 } })),
            _ => {}
        }
    }
}

fn methods(seen: &Seen) -> Vec<String> {
    seen.lock()
        .unwrap()
        .iter()
        .filter_map(|m| m["method"].as_str().map(str::to_owned))
        .collect()
}

fn generate(model: &CodexModel, request: &GenRequest) -> (Result<GenStats, ModelError>, String) {
    let mut text = String::new();
    let r = model.generate(request, &mut |piece| {
        text.push_str(piece);
        ControlFlow::Continue(())
    });
    (r, text)
}

#[test]
fn introduces_itself_and_reads_the_account() {
    let (codex, seen) = stand_in(Script::default());
    assert_eq!(codex.account(), Ok(CodexAccount::SignedOut));
    let first = seen.lock().unwrap()[0].clone();
    assert_eq!(first["method"], "initialize");
    assert_eq!(first["params"]["clientInfo"]["name"], "juvo");
    assert!(
        first.get("jsonrpc").is_none(),
        "Codex's protocol leaves it out"
    );
    assert_eq!(methods(&seen)[1], "initialized");

    let (codex, _) = stand_in(Script {
        account: json!({ "account": { "type": "chatgpt", "email": "asha@example.com",
            "planType": "plus" }, "requiresOpenaiAuth": true }),
        ..Script::default()
    });
    assert_eq!(
        codex.account(),
        Ok(CodexAccount::ChatGpt {
            email: Some("asha@example.com".into()),
            plan: Some("plus".into())
        })
    );
}

#[test]
fn lists_the_models_it_offers_without_hidden_ones() {
    let (codex, _) = stand_in(Script::default());
    let models = codex.models().unwrap();
    let ids: Vec<_> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["gpt-sol", "gpt-luna-mini"]);
    assert!(models[0].vision && models[0].default);
    assert!(!models[1].vision);
}

#[test]
fn signs_in_through_codex_in_the_browser() {
    let (codex, _) = stand_in(Script::default());
    let sign_in = codex.begin_sign_in().unwrap();
    assert!(sign_in.url.starts_with("https://"));
    assert_eq!(
        codex.finish_sign_in(&sign_in, &StopToken::new(), Duration::from_secs(5)),
        Ok(())
    );
}

#[test]
fn a_stopped_sign_in_is_cancelled_at_codex() {
    let (codex, seen) = stand_in(Script::default());
    let pending = CodexSignIn {
        login_id: "other".into(),
        url: "https://x".into(),
    };
    let stop = StopToken::new();
    stop.stop();
    assert_eq!(
        codex.finish_sign_in(&pending, &stop, Duration::from_secs(5)),
        Err(CodexError::Cancelled)
    );
    assert!(methods(&seen).contains(&"account/login/cancel".to_owned()));
}

#[test]
fn plans_read_only_and_streams_the_answer() {
    let (codex, seen) = stand_in(Script::default());
    let model = CodexModel::with(codex, "gpt-sol", false);
    let request = GenRequest::new("You are Juvo's planner.", "Open the calculator");
    let (result, text) = generate(&model, &request);
    result.unwrap();
    assert_eq!(text, "{\"act\":\"open\",\"app\":\"Calculator\"}\n");

    let sent = seen.lock().unwrap().clone();
    let thread = sent.iter().find(|m| m["method"] == "thread/start").unwrap();
    assert_eq!(thread["params"]["approvalPolicy"], "never");
    assert_eq!(thread["params"]["sandbox"], "read-only");
    let turn = sent.iter().find(|m| m["method"] == "turn/start").unwrap();
    assert_eq!(turn["params"]["sandboxPolicy"]["type"], "readOnly");
    assert_eq!(turn["params"]["model"], "gpt-sol");
    let words = turn["params"]["input"][0]["text"].as_str().unwrap();
    assert!(words.starts_with("You are Juvo's planner."));
    assert!(words.ends_with("Open the calculator"));
    assert_eq!(
        turn["params"]["input"].as_array().unwrap().len(),
        1,
        "no picture"
    );
    // The conversation is not left behind in Codex.
    assert!(methods(&seen).contains(&"thread/delete".to_owned()));
}

#[test]
fn a_picture_goes_along_only_when_allowed_and_never_to_disk() {
    let (codex, seen) = stand_in(Script::default());
    let model = CodexModel::with(codex, "gpt-sol", true);
    let mut request = GenRequest::new("s", "p");
    request.images.push(ImageInput {
        width: 4,
        height: 4,
        rgb: vec![200; 48],
    });
    generate(&model, &request).0.unwrap();
    let sent = seen.lock().unwrap().clone();
    let turn = sent.iter().find(|m| m["method"] == "turn/start").unwrap();
    let picture = &turn["params"]["input"][1];
    assert_eq!(picture["type"], "image");
    assert!(picture["url"]
        .as_str()
        .unwrap()
        .starts_with("data:image/jpeg;base64,"));
}

#[test]
fn every_command_codex_wants_to_run_is_declined() {
    let (codex, seen) = stand_in(Script {
        asks_approval: true,
        ..Script::default()
    });
    let model = CodexModel::with(codex, "gpt-sol", false);
    generate(&model, &GenRequest::new("s", "p")).0.unwrap();
    let sent = seen.lock().unwrap().clone();
    let answer = sent.iter().find(|m| m["id"] == json!(900)).unwrap();
    assert_eq!(answer["result"]["decision"], "decline");
}

#[test]
fn stopping_early_interrupts_the_turn() {
    let (codex, seen) = stand_in(Script::default());
    let model = CodexModel::with(codex, "gpt-sol", false);
    let mut got = String::new();
    model
        .generate(&GenRequest::new("s", "p"), &mut |piece| {
            got.push_str(piece);
            ControlFlow::Break(())
        })
        .unwrap();
    assert_eq!(got, "{\"act\":\"open\",");
    assert!(methods(&seen).contains(&"turn/interrupt".to_owned()));
}

#[test]
fn failures_are_named_by_kind_never_by_codex_text() {
    for (info, expected) in [
        (json!("usageLimitExceeded"), ModelError::RateLimited),
        (json!("unauthorized"), ModelError::SignedOut),
        (json!("contextWindowExceeded"), ModelError::ContextOverflow),
        (
            json!({ "httpConnectionFailed": { "httpStatusCode": 503 } }),
            ModelError::Unreachable(LABEL.into()),
        ),
    ] {
        let (codex, _) = stand_in(Script {
            pieces: vec![],
            end: json!({ "status": "failed", "error": {
                "message": "secret prompt text", "codexErrorInfo": info } }),
            ..Script::default()
        });
        let model = CodexModel::with(codex, "gpt-sol", false);
        let (result, _) = generate(&model, &GenRequest::new("s", "p"));
        let error = result.unwrap_err();
        assert_eq!(error, expected);
        assert!(!error.to_string().contains("secret"));
    }
}

#[test]
fn an_older_codex_without_ephemeral_threads_still_plans() {
    let (codex, seen) = stand_in(Script {
        strict_threads: true,
        ..Script::default()
    });
    let model = CodexModel::with(codex, "gpt-sol", false);
    let (result, text) = generate(&model, &GenRequest::new("s", "p"));
    result.unwrap();
    assert!(!text.is_empty());
    let starts = methods(&seen)
        .iter()
        .filter(|m| *m == "thread/start")
        .count();
    assert_eq!(starts, 2);
}

#[test]
fn finds_codex_where_installers_put_it() {
    let dir = std::env::temp_dir().join(format!("juvo-codex-find-{}", std::process::id()));
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let empty = dir.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    assert_eq!(find_codex_in(std::slice::from_ref(&empty)), None);
    let name = if cfg!(windows) { "codex.cmd" } else { "codex" };
    std::fs::write(bin.join(name), b"").unwrap();
    assert_eq!(find_codex_in(&[empty, bin.clone()]), Some(bin.join(name)));
    let _ = std::fs::remove_dir_all(&dir);
}
