//! Codex app-server's protocol: JSON-RPC messages, one per line, without the
//! `"jsonrpc"` member, over the server's standard input and output.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// Lines longer than this are not read whole (a runaway server).
const MAX_LINE: u64 = 8 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum RpcFail {
    /// The server's output ended: it stopped or crashed.
    Gone,
    Timeout,
    /// The server answered with an error. Only its numeric code is kept:
    /// its message is free text and could repeat what was sent.
    Error(i64),
}

pub(super) struct Rpc {
    out: Mutex<Box<dyn Write + Send>>,
    inbox: Mutex<Receiver<Value>>,
    /// Notifications that arrived while waiting for an answer.
    queued: Mutex<VecDeque<Value>>,
    next_id: AtomicU64,
}

impl Rpc {
    pub fn new(out: Box<dyn Write + Send>, input: Box<dyn Read + Send>) -> Self {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(input);
            loop {
                let mut line = String::new();
                match (&mut reader).take(MAX_LINE).read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                // Anything that is not a JSON object (a stray log line) is skipped.
                if let Ok(value @ Value::Object(_)) = serde_json::from_str::<Value>(line.trim()) {
                    if tx.send(value).is_err() {
                        break;
                    }
                }
            }
        });
        Self {
            out: Mutex::new(out),
            inbox: Mutex::new(rx),
            queued: Mutex::new(VecDeque::new()),
            next_id: AtomicU64::new(0),
        }
    }

    fn send(&self, message: &Value) -> Result<(), RpcFail> {
        let mut line = serde_json::to_vec(message).map_err(|_| RpcFail::Gone)?;
        line.push(b'\n');
        let mut out = self.out.lock().unwrap_or_else(|e| e.into_inner());
        out.write_all(&line)
            .and_then(|()| out.flush())
            .map_err(|_| RpcFail::Gone)
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<(), RpcFail> {
        self.send(&json!({ "method": method, "params": params }))
    }

    /// Sends a request and waits for its answer. Notifications that arrive
    /// meanwhile are kept for [`Self::next_event`].
    pub fn request(&self, method: &str, params: Value, wait: Duration) -> Result<Value, RpcFail> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.send(&json!({ "method": method, "id": id, "params": params }))?;
        let end = Instant::now() + wait;
        loop {
            let message = self.receive(end)?;
            if message.get("method").is_none() && message["id"] == json!(id) {
                if let Some(error) = message.get("error") {
                    return Err(RpcFail::Error(error["code"].as_i64().unwrap_or(0)));
                }
                return Ok(message.get("result").cloned().unwrap_or(Value::Null));
            }
            if message.get("method").is_some() {
                self.queued
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push_back(message);
            }
        }
    }

    /// The next notification, waiting up to `wait`; `None` when none came.
    pub fn next_event(&self, wait: Duration) -> Result<Option<Value>, RpcFail> {
        if let Some(event) = self
            .queued
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_front()
        {
            return Ok(Some(event));
        }
        match self.receive(Instant::now() + wait) {
            Ok(message) if message.get("method").is_some() => Ok(Some(message)),
            // A late answer to a request nobody waits for any more.
            Ok(_) => Ok(None),
            Err(RpcFail::Timeout) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The next message, answering the server's own requests on the way.
    fn receive(&self, end: Instant) -> Result<Value, RpcFail> {
        let inbox = self.inbox.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let message = match inbox.recv_timeout(left) {
                Ok(m) => m,
                Err(RecvTimeoutError::Timeout) => return Err(RpcFail::Timeout),
                Err(RecvTimeoutError::Disconnected) => return Err(RpcFail::Gone),
            };
            if message.get("method").is_some() && message.get("id").is_some() {
                self.answer(&message)?;
                continue;
            }
            return Ok(message);
        }
    }

    /// The server asks the client something: whether a command or a file
    /// change may run, most often. Juvo plans only, so the answer is always
    /// no, and anything else is not offered.
    fn answer(&self, request: &Value) -> Result<(), RpcFail> {
        let id = request["id"].clone();
        let method = request["method"].as_str().unwrap_or_default();
        let reply = if method.ends_with("requestApproval") {
            json!({ "id": id, "result": { "decision": "decline" } })
        } else {
            json!({ "id": id, "error": { "code": -32601, "message": "not offered by Juvo" } })
        };
        self.send(&reply)
    }
}
