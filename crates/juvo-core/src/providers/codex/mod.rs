//! The user's own Codex app on this computer, signed in with their ChatGPT
//! plan, as a planner. Juvo starts `codex app-server` and talks to it over
//! its standard input and output, in the protocol OpenAI documents for it.
//! Codex signs in, keeps and renews its tokens itself: Juvo never reads
//! them. "Sign in with ChatGPT" is the better way, and OpenAI recommends it;
//! this one is for people who already use Codex.
//!
//! Juvo only plans with it: every turn is read-only, approvals are never
//! asked for, and any command or file change Codex proposes is declined.

mod rpc;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use self::rpc::{Rpc, RpcFail};
use super::image::jpeg_base64;
use crate::brain::model::{GenRequest, GenStats, Model, ModelError};
use crate::stop::StopToken;

/// What the bar and Setup call this way of planning.
pub const LABEL: &str = "ChatGPT through Codex";
/// Where to get Codex, for the "Get Codex" button.
pub const GET_CODEX_URL: &str = "https://developers.openai.com/codex";

const QUICK: Duration = Duration::from_secs(15);
const TURN_LIMIT: Duration = Duration::from_secs(180);
const POLL: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CodexError {
    #[error("Codex is not installed on this computer")]
    NotInstalled,
    #[error("Codex could not be started")]
    Start,
    #[error("Codex stopped answering")]
    Gone,
    #[error("Codex did not answer in time")]
    Timeout,
    #[error("Codex turned the request down")]
    Refused,
    #[error("the sign-in did not finish")]
    SignInFailed,
    #[error("the sign-in was cancelled")]
    Cancelled,
}

impl From<RpcFail> for CodexError {
    fn from(f: RpcFail) -> Self {
        match f {
            RpcFail::Gone => CodexError::Gone,
            RpcFail::Timeout => CodexError::Timeout,
            RpcFail::Error(_) => CodexError::Refused,
        }
    }
}

/// Who Codex is signed in as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodexAccount {
    SignedOut,
    /// With the user's ChatGPT plan. Email and plan as Codex reports them.
    ChatGpt {
        email: Option<String>,
        plan: Option<String>,
    },
    /// With an API key: that is paid by the key, not the plan.
    ApiKey,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexModelInfo {
    /// What to ask Codex for.
    pub id: String,
    pub name: String,
    pub vision: bool,
    pub default: bool,
}

/// A sign-in waiting for the user in their browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexSignIn {
    pub login_id: String,
    /// OpenAI's page, to open in the user's browser.
    pub url: String,
}

/// Finds the `codex` program: on the PATH, or where installers put it. An
/// app started from the Dock gets a short PATH, so the usual places are
/// looked at too.
pub fn find_codex() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    dirs.extend(usual_dirs());
    find_codex_in(&dirs)
}

fn usual_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    if cfg!(windows) {
        if let Some(app_data) = std::env::var_os("APPDATA") {
            dirs.push(PathBuf::from(app_data).join("npm"));
        }
    } else {
        dirs.push("/opt/homebrew/bin".into());
        dirs.push("/usr/local/bin".into());
    }
    if let Some(home) = home {
        for sub in [
            ".local/bin",
            ".npm-global/bin",
            ".bun/bin",
            ".volta/bin",
            ".cargo/bin",
        ] {
            dirs.push(home.join(sub));
        }
        // Node versions installed with nvm.
        if let Ok(versions) = std::fs::read_dir(home.join(".nvm/versions/node")) {
            dirs.extend(versions.flatten().map(|v| v.path().join("bin")));
        }
    }
    dirs
}

/// The first `codex` in `dirs`.
pub fn find_codex_in(dirs: &[PathBuf]) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["codex.exe", "codex.cmd"]
    } else {
        &["codex"]
    };
    dirs.iter()
        .flat_map(|d| names.iter().map(move |n| d.join(n)))
        .find(|p| p.is_file())
}

/// One running `codex app-server`.
pub struct Codex {
    rpc: Rpc,
    child: Option<Child>,
}

impl Codex {
    /// Starts Codex at `path` and introduces Juvo to it.
    pub fn start(path: &Path) -> Result<Self, CodexError> {
        let mut command = Command::new(path);
        command
            .arg("app-server")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // Codex installed with npm is started by Node, which an app from the
        // Dock may not find: the folder Codex is in usually has it.
        if let Some(dir) = path.parent() {
            let mut dirs = vec![dir.to_path_buf()];
            dirs.extend(usual_dirs());
            if let Some(old) = std::env::var_os("PATH") {
                dirs.extend(std::env::split_paths(&old));
            }
            if let Ok(joined) = std::env::join_paths(dirs) {
                command.env("PATH", joined);
            }
        }
        let mut child = command.spawn().map_err(|_| CodexError::Start)?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            return Err(CodexError::Start);
        };
        let mut codex = Self {
            rpc: Rpc::new(Box::new(stdin), Box::new(stdout)),
            child: Some(child),
        };
        codex.introduce()?;
        Ok(codex)
    }

    /// Over any pipe pair: the tests' stand-in for the app-server.
    #[cfg(test)]
    fn over(
        out: Box<dyn std::io::Write + Send>,
        input: Box<dyn std::io::Read + Send>,
    ) -> Result<Self, CodexError> {
        let mut codex = Self {
            rpc: Rpc::new(out, input),
            child: None,
        };
        codex.introduce()?;
        Ok(codex)
    }

    fn introduce(&mut self) -> Result<(), CodexError> {
        let info = json!({
            "clientInfo": {
                "name": "juvo",
                "title": "Juvo",
                "version": env!("CARGO_PKG_VERSION"),
            }
        });
        self.rpc.request("initialize", info, QUICK)?;
        self.rpc.notify("initialized", json!({}))?;
        Ok(())
    }

    pub fn account(&self) -> Result<CodexAccount, CodexError> {
        let result = self
            .rpc
            .request("account/read", json!({ "refreshToken": false }), QUICK)?;
        let account = &result["account"];
        let text = |key: &str| account[key].as_str().map(str::to_owned);
        Ok(match account["type"].as_str() {
            Some("chatgpt") => CodexAccount::ChatGpt {
                email: text("email"),
                plan: text("planType"),
            },
            Some("apiKey") => CodexAccount::ApiKey,
            _ => CodexAccount::SignedOut,
        })
    }

    /// Starts Codex's own sign-in. Open [`CodexSignIn::url`] in the user's
    /// browser, then wait with [`Self::finish_sign_in`].
    pub fn begin_sign_in(&self) -> Result<CodexSignIn, CodexError> {
        let result =
            self.rpc
                .request("account/login/start", json!({ "type": "chatgpt" }), QUICK)?;
        match (result["loginId"].as_str(), result["authUrl"].as_str()) {
            (Some(id), Some(url)) if url.starts_with("https://") => Ok(CodexSignIn {
                login_id: id.to_owned(),
                url: url.to_owned(),
            }),
            _ => Err(CodexError::SignInFailed),
        }
    }

    /// Waits until the user is done in the browser, or `timeout`, or `stop`.
    pub fn finish_sign_in(
        &self,
        sign_in: &CodexSignIn,
        stop: &StopToken,
        timeout: Duration,
    ) -> Result<(), CodexError> {
        let end = Instant::now() + timeout;
        let cancel = || {
            let params = json!({ "loginId": sign_in.login_id });
            let _ = self.rpc.request("account/login/cancel", params, QUICK);
        };
        loop {
            if stop.is_stopped() {
                cancel();
                return Err(CodexError::Cancelled);
            }
            if Instant::now() >= end {
                cancel();
                return Err(CodexError::Timeout);
            }
            let Some(event) = self.rpc.next_event(POLL)? else {
                continue;
            };
            let params = &event["params"];
            if event["method"] == "account/login/completed"
                && params["loginId"].as_str() == Some(sign_in.login_id.as_str())
            {
                return if params["success"] == json!(true) {
                    Ok(())
                } else {
                    Err(CodexError::SignInFailed)
                };
            }
        }
    }

    pub fn models(&self) -> Result<Vec<CodexModelInfo>, CodexError> {
        let params = json!({ "limit": 50, "includeHidden": false });
        let result = self.rpc.request("model/list", params, QUICK)?;
        let list = result["data"].as_array().cloned().unwrap_or_default();
        Ok(list
            .iter()
            .filter(|m| m["hidden"] != json!(true))
            .filter_map(|m| {
                let id = m["model"].as_str().or_else(|| m["id"].as_str())?.to_owned();
                let name = m["displayName"].as_str().unwrap_or(&id).to_owned();
                // No list of what it takes means text and pictures.
                let vision = m["inputModalities"]
                    .as_array()
                    .is_none_or(|kinds| kinds.iter().any(|k| k == "image"));
                Some(CodexModelInfo {
                    id,
                    name,
                    vision,
                    default: m["isDefault"] == json!(true),
                })
            })
            .collect())
    }

    /// One planning turn: `text` (and a picture of the screen, as a data
    /// address so it never touches the disk) in, the answer streamed to
    /// `on_text`. Read-only, with no approvals; the thread is deleted after.
    fn turn(
        &self,
        model: &str,
        text: &str,
        image: Option<String>,
        on_text: &mut dyn FnMut(&str) -> ControlFlow<()>,
    ) -> Result<(), ModelError> {
        let gone = |f: RpcFail| match f {
            RpcFail::Timeout => ModelError::Timeout,
            RpcFail::Gone => ModelError::Unreachable(LABEL.into()),
            RpcFail::Error(_) => ModelError::Refused,
        };
        let workspace = std::env::temp_dir().join("juvo-codex");
        let _ = std::fs::create_dir_all(&workspace);
        let mut thread_params = json!({
            "model": model,
            "cwd": workspace,
            "approvalPolicy": "never",
            "sandbox": "read-only",
            "ephemeral": true,
        });
        let started = match self
            .rpc
            .request("thread/start", thread_params.clone(), QUICK)
        {
            // An older Codex may not know "ephemeral": the thread is deleted after anyway.
            Err(RpcFail::Error(_)) => {
                thread_params.as_object_mut().map(|p| p.remove("ephemeral"));
                self.rpc.request("thread/start", thread_params, QUICK)
            }
            other => other,
        }
        .map_err(gone)?;
        let Some(thread) = started["thread"]["id"].as_str().map(str::to_owned) else {
            return Err(ModelError::Backend("Codex started no conversation".into()));
        };
        let mut input = vec![json!({ "type": "text", "text": text })];
        if let Some(url) = image {
            input.push(json!({ "type": "image", "url": url }));
        }
        let result = self.stream_turn(&thread, model, input, on_text, &gone);
        let _ = self
            .rpc
            .request("thread/delete", json!({ "threadId": thread }), QUICK);
        result
    }

    fn stream_turn(
        &self,
        thread: &str,
        model: &str,
        input: Vec<Value>,
        on_text: &mut dyn FnMut(&str) -> ControlFlow<()>,
        gone: &dyn Fn(RpcFail) -> ModelError,
    ) -> Result<(), ModelError> {
        let params = json!({
            "threadId": thread,
            "input": input,
            "approvalPolicy": "never",
            "sandboxPolicy": { "type": "readOnly" },
            "model": model,
            "effort": "low",
        });
        let turn = self
            .rpc
            .request("turn/start", params, QUICK)
            .map_err(gone)?;
        let turn_id = turn["turn"]["id"].as_str().unwrap_or_default().to_owned();
        let end = Instant::now() + TURN_LIMIT;
        let mut streamed = false;
        let mut stopped = false;
        loop {
            if Instant::now() >= end {
                self.interrupt(thread, &turn_id);
                return Err(ModelError::Timeout);
            }
            let Some(event) = self.rpc.next_event(POLL).map_err(gone)? else {
                continue;
            };
            let params = &event["params"];
            match event["method"].as_str().unwrap_or_default() {
                "item/agentMessage/delta" if !stopped => {
                    if let Some(piece) = params["delta"].as_str() {
                        streamed = true;
                        if on_text(piece).is_break() {
                            stopped = true;
                            self.interrupt(thread, &turn_id);
                        }
                    }
                }
                // The whole message, for a Codex that sends no pieces.
                "item/completed" if !streamed && !stopped => {
                    let item = &params["item"];
                    if item["type"] == "agentMessage" {
                        if let Some(text) = item["text"].as_str() {
                            streamed = true;
                            if on_text(text).is_break() {
                                stopped = true;
                            }
                        }
                    }
                }
                "turn/completed" => {
                    let turn = &params["turn"];
                    return match turn["status"].as_str() {
                        Some("completed") => Ok(()),
                        Some("interrupted") if stopped => Ok(()),
                        _ => Err(turn_error(&turn["error"])),
                    };
                }
                "error" if params["willRetry"] != json!(true) => {
                    return Err(turn_error(&params["error"]));
                }
                _ => {}
            }
        }
    }

    fn interrupt(&self, thread: &str, turn: &str) {
        let params = json!({ "threadId": thread, "turnId": turn });
        let _ = self.rpc.request("turn/interrupt", params, QUICK);
    }
}

impl Drop for Codex {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Why a turn failed, from Codex's error kind only: its message is free
/// text and is never shown or logged.
fn turn_error(error: &Value) -> ModelError {
    let info = &error["codexErrorInfo"];
    let kind = info
        .as_str()
        .map(str::to_owned)
        .or_else(|| info.as_object().and_then(|o| o.keys().next().cloned()))
        .unwrap_or_default();
    match kind.as_str() {
        "usageLimitExceeded" => ModelError::RateLimited,
        "unauthorized" => ModelError::SignedOut,
        "contextWindowExceeded" => ModelError::ContextOverflow,
        "httpConnectionFailed" | "responseStreamConnectionFailed" => {
            ModelError::Unreachable(LABEL.into())
        }
        "badRequest" => ModelError::Refused,
        _ => ModelError::Backend("Codex could not finish the request".into()),
    }
}

/// Codex as Juvo's planner. Codex is started when first needed and again if
/// it stopped; one turn runs at a time.
pub struct CodexModel {
    path: PathBuf,
    model: String,
    vision: bool,
    codex: Mutex<Option<Codex>>,
}

impl CodexModel {
    /// `vision`: the model takes pictures and the user allows sending them.
    pub fn new(path: PathBuf, model: String, vision: bool) -> Self {
        Self {
            path,
            model,
            vision,
            codex: Mutex::new(None),
        }
    }

    /// With a Codex that is already running (the one `connect` checked).
    pub fn running(codex: Codex, path: PathBuf, model: String, vision: bool) -> Self {
        Self {
            path,
            model,
            vision,
            codex: Mutex::new(Some(codex)),
        }
    }

    #[cfg(test)]
    fn with(codex: Codex, model: &str, vision: bool) -> Self {
        Self {
            path: PathBuf::new(),
            model: model.into(),
            vision,
            codex: Mutex::new(Some(codex)),
        }
    }
}

impl Model for CodexModel {
    fn name(&self) -> &str {
        &self.model
    }

    fn supports_vision(&self) -> bool {
        self.vision
    }

    fn generate(
        &self,
        request: &GenRequest,
        on_text: &mut dyn FnMut(&str) -> ControlFlow<()>,
    ) -> Result<GenStats, ModelError> {
        let start = Instant::now();
        // Codex has its own instructions; Juvo's go first in the message,
        // with a reminder that only an answer in words is wanted.
        let text = format!(
            "{}\n\nAnswer only with text in the format above. Do not run commands, read files or use any tool.\n\n{}",
            request.system, request.prompt
        );
        let image = if self.vision {
            request
                .images
                .first()
                .and_then(jpeg_base64)
                .map(|b64| format!("data:image/jpeg;base64,{b64}"))
        } else {
            None
        };
        let first: Cell<Option<Duration>> = Cell::new(None);
        let pieces = Cell::new(0u32);
        let mut sink = |piece: &str| {
            if first.get().is_none() {
                first.set(Some(start.elapsed()));
            }
            pieces.set(pieces.get() + 1);
            on_text(piece)
        };
        let mut slot = self.codex.lock().unwrap_or_else(|e| e.into_inner());
        for attempt in 0..2 {
            if slot.is_none() {
                let started =
                    Codex::start(&self.path).map_err(|_| ModelError::Unreachable(LABEL.into()))?;
                *slot = Some(started);
            }
            let Some(codex) = slot.as_ref() else {
                return Err(ModelError::Unreachable(LABEL.into()));
            };
            match codex.turn(&self.model, &text, image.clone(), &mut sink) {
                // Codex stopped: start it again once, unless it already answered.
                Err(ModelError::Unreachable(_)) if attempt == 0 && first.get().is_none() => {
                    *slot = None;
                }
                Err(e) => return Err(e),
                Ok(()) => break,
            }
        }
        Ok(GenStats {
            prompt_tokens: 0,
            output_tokens: pieces.get(),
            time_to_first_token: first.get(),
            total: start.elapsed(),
        })
    }
}
