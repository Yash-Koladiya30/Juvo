//! Local model inference for Juvo through llama.cpp.
//!
//! [`LocalModel`] implements `juvo_core::brain::model::Model`: text models,
//! and vision models when a multimodal projector (`mmproj`) is given.
//! Prompts and outputs are never logged.

mod chat;
mod utf8;

use std::num::NonZeroU32;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use juvo_core::brain::model::{GenRequest, GenStats, Model, ModelError};
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::context::session::{LlamaStateSeqFlags, SeqState};
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaChatMessage, LlamaModel};
use llama_cpp_2::mtmd::{
    mtmd_default_marker, MtmdBitmap, MtmdContext, MtmdContextParams, MtmdInputText,
};
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;

pub use utf8::Utf8Stream;

const N_BATCH: u32 = 512;
/// How many processed instruction prefixes to keep (planner and decider).
const KEEP_PREFIXES: usize = 2;
/// Shorter prefixes are cheaper to read again than to restore.
const MIN_PREFIX: usize = 64;

static BACKEND: OnceLock<Result<LlamaBackend, String>> = OnceLock::new();

fn backend() -> Result<&'static LlamaBackend, ModelError> {
    BACKEND
        .get_or_init(|| {
            llama_cpp_2::send_logs_to_tracing(
                llama_cpp_2::LogOptions::default().with_logs_enabled(false),
            );
            LlamaBackend::init().map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| ModelError::Backend(e.clone()))
}

fn backend_err(context: &str) -> impl Fn(&dyn std::fmt::Display) -> ModelError + '_ {
    move |e| ModelError::Backend(format!("{context}: {e}"))
}

#[derive(Debug, Clone)]
pub struct LocalModelConfig {
    pub model_path: PathBuf,
    /// Multimodal projector for vision models.
    pub mmproj_path: Option<PathBuf>,
    pub context_tokens: u32,
    /// Layers offloaded to the GPU (Metal/CUDA/Vulkan); 0 = CPU only.
    pub gpu_layers: u32,
    pub threads: Option<i32>,
}

impl LocalModelConfig {
    pub fn new(model_path: impl Into<PathBuf>) -> Self {
        Self {
            model_path: model_path.into(),
            mmproj_path: None,
            context_tokens: 8192,
            gpu_layers: if cfg!(target_os = "macos") { 999 } else { 0 },
            threads: None,
        }
    }
}

/// The model's state after reading the start of a prompt. The instructions
/// are the same on every call, so they only need to be read once.
struct Prefix {
    tokens: Vec<LlamaToken>,
    state: SeqState,
}

/// A llama.cpp model loaded in memory.
pub struct LocalModel {
    name: String,
    model: LlamaModel,
    mtmd: Option<Mutex<MtmdContext>>,
    config: LocalModelConfig,
    /// One generation at a time per model; holds the kept prefixes, most
    /// recently used last.
    prefixes: Mutex<Vec<Prefix>>,
}

// SAFETY: llama.cpp models are read-only after load and usable from any
// thread; contexts are created per call and generation is serialised.
unsafe impl Send for LocalModel {}
unsafe impl Sync for LocalModel {}

impl LocalModel {
    pub fn load(config: LocalModelConfig) -> Result<Self, ModelError> {
        if !config.model_path.exists() {
            return Err(ModelError::Backend("model file not found".into()));
        }
        let backend = backend()?;
        let params = LlamaModelParams::default().with_n_gpu_layers(config.gpu_layers);
        let model = LlamaModel::load_from_file(backend, &config.model_path, &params)
            .map_err(|e| backend_err("load model")(&e))?;
        let mtmd = match &config.mmproj_path {
            Some(p) => {
                let path = p
                    .to_str()
                    .ok_or_else(|| ModelError::Backend("bad projector path".into()))?;
                let params = MtmdContextParams {
                    use_gpu: config.gpu_layers > 0,
                    ..MtmdContextParams::default()
                };
                let ctx = MtmdContext::init_from_file(path, &model, &params)
                    .map_err(|e| backend_err("load projector")(&e))?;
                Some(Mutex::new(ctx))
            }
            None => None,
        };
        let name = file_stem(&config.model_path);
        Ok(Self {
            name,
            model,
            mtmd,
            config,
            prefixes: Mutex::new(Vec::new()),
        })
    }

    fn prompt_text(&self, request: &GenRequest) -> Result<String, ModelError> {
        let markers: String = request
            .images
            .iter()
            .map(|_| format!("{}\n", mtmd_default_marker()))
            .collect();
        let user = format!("{markers}{}", request.prompt);
        let Ok(template) = self.model.chat_template(None) else {
            return Ok(format!("{}\n\nUser: {user}\nAssistant:", request.system));
        };
        if let Some(p) = template
            .to_str()
            .ok()
            .and_then(|t| chat::prompt(t, &request.system, &user))
        {
            return Ok(p);
        }
        // llama.cpp recognises the common formats by itself.
        let msg = |role: &str, content: &str| {
            LlamaChatMessage::new(role.into(), content.into())
                .map_err(|e| backend_err("message")(&e))
        };
        let mut messages = Vec::new();
        if !request.system.is_empty() {
            messages.push(msg("system", &request.system)?);
        }
        messages.push(msg("user", &user)?);
        self.model
            .apply_chat_template(&template, &messages, true)
            .map_err(|e| backend_err("chat template")(&e))
    }

    /// Brings the context to the end of the prompt's instructions, from a
    /// kept state when there is one. Returns how many tokens are done.
    fn read_prefix(
        &self,
        ctx: &mut LlamaContext<'_>,
        request: &GenRequest,
        tokens: &[LlamaToken],
        kept: &mut Vec<Prefix>,
    ) -> Result<usize, ModelError> {
        // At least one token must remain, to get output from.
        let usable = |p: &Prefix| p.tokens.len() < tokens.len() && tokens.starts_with(&p.tokens);
        if let Some(i) = kept.iter().position(usable) {
            let p = kept.remove(i);
            let n = p.tokens.len();
            ctx.state_seq_set(&p.state, 0)
                .map_err(|e| backend_err("restore state")(&e))?;
            kept.push(p);
            return Ok(n);
        }
        // Whatever this prompt shares with one that has another request is
        // the fixed part.
        let other = GenRequest::new(request.system.clone(), "\u{1}");
        let other = self.prompt_text(&other)?;
        let other = self.model.vocab().tokenize(other.as_bytes(), true, true);
        let shared = tokens
            .iter()
            .zip(&other)
            .take_while(|(a, b)| a == b)
            .count()
            .min(tokens.len().saturating_sub(1));
        if shared < MIN_PREFIX {
            return Ok(0);
        }
        read_tokens(ctx, &tokens[..shared], 0, false)?;
        let state = ctx
            .state_seq_get(0, LlamaStateSeqFlags::empty())
            .map_err(|e| backend_err("keep state")(&e))?;
        if kept.len() >= KEEP_PREFIXES {
            kept.remove(0);
        }
        kept.push(Prefix {
            tokens: tokens[..shared].to_vec(),
            state,
        });
        Ok(shared)
    }
}

/// Feeds tokens to the model, starting at position `from`. `last` asks for
/// output after the final token.
fn read_tokens(
    ctx: &mut LlamaContext<'_>,
    tokens: &[LlamaToken],
    from: usize,
    last: bool,
) -> Result<(), ModelError> {
    let mut batch = LlamaBatch::new(N_BATCH as usize, 1);
    let mut pos = from;
    let end = from + tokens.len();
    for chunk in tokens.chunks(N_BATCH as usize) {
        batch.clear();
        for t in chunk {
            batch
                .add(*t, pos as i32, &[0], last && pos + 1 == end)
                .map_err(|e| backend_err("batch")(&e))?;
            pos += 1;
        }
        ctx.decode(&mut batch)
            .map_err(|e| backend_err("decode")(&e))?;
    }
    Ok(())
}

fn file_stem(p: &Path) -> String {
    p.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("local-model")
        .to_owned()
}

impl Model for LocalModel {
    fn name(&self) -> &str {
        &self.name
    }

    fn supports_vision(&self) -> bool {
        self.mtmd
            .as_ref()
            .is_some_and(|m| m.lock().map(|m| m.support_vision()).unwrap_or(false))
    }

    fn generate(
        &self,
        request: &GenRequest,
        on_text: &mut dyn FnMut(&str) -> ControlFlow<()>,
    ) -> Result<GenStats, ModelError> {
        let mut prefixes = self.prefixes.lock().unwrap_or_else(|e| e.into_inner());
        if !request.images.is_empty() && !self.supports_vision() {
            return Err(ModelError::NoVision);
        }
        let start = Instant::now();
        let backend = backend()?;
        let n_ctx = self.config.context_tokens.max(512);
        let mut cparams = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(n_ctx))
            .with_n_batch(N_BATCH)
            .with_n_ubatch(N_BATCH);
        if let Some(t) = self.config.threads {
            cparams = cparams.with_n_threads(t);
        }
        let mut ctx = self
            .model
            .new_context(backend, cparams)
            .map_err(|e| backend_err("context")(&e))?;
        let prompt = self.prompt_text(request)?;

        // Evaluate the prompt.
        let mut n_past: i32;
        let prompt_tokens: u32;
        if request.images.is_empty() {
            let tokens = self.model.vocab().tokenize(prompt.as_bytes(), true, true);
            prompt_tokens = tokens.len() as u32;
            if prompt_tokens + request.max_tokens > n_ctx {
                return Err(ModelError::ContextOverflow);
            }
            let ready = self.read_prefix(&mut ctx, request, &tokens, &mut prefixes)?;
            read_tokens(&mut ctx, &tokens[ready..], ready, true)?;
            n_past = tokens.len() as i32;
        } else {
            let mut mtmd = self
                .mtmd
                .as_ref()
                .ok_or(ModelError::NoVision)?
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let bitmaps = request
                .images
                .iter()
                .map(|img| MtmdBitmap::from_image_data(img.width, img.height, &img.rgb))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| backend_err("image")(&e))?;
            let refs: Vec<&MtmdBitmap> = bitmaps.iter().collect();
            let text = MtmdInputText {
                text: prompt,
                add_special: true,
                parse_special: true,
            };
            let chunks = mtmd
                .tokenize(text, &refs)
                .map_err(|e| backend_err("tokenize")(&e))?;
            prompt_tokens = chunks.total_tokens() as u32;
            if prompt_tokens + request.max_tokens > n_ctx {
                return Err(ModelError::ContextOverflow);
            }
            n_past = chunks
                .eval_chunks(&mut mtmd, &mut ctx, 0, 0, N_BATCH as i32, true)
                .map_err(|e| backend_err("eval")(&e))?;
        }

        let mut sampler = match &request.grammar {
            Some(g) => {
                let grammar = LlamaSampler::grammar(&self.model, g, "root")
                    .map_err(|e| backend_err("grammar")(&e))?;
                let pick = if request.temperature > 0.0 {
                    LlamaSampler::chain_simple([
                        LlamaSampler::temp(request.temperature),
                        LlamaSampler::dist(0x4A55),
                    ])
                } else {
                    LlamaSampler::greedy()
                };
                LlamaSampler::chain_simple([grammar, pick])
            }
            None if request.temperature > 0.0 => LlamaSampler::chain_simple([
                LlamaSampler::temp(request.temperature),
                LlamaSampler::dist(0x4A55),
            ]),
            None => LlamaSampler::greedy(),
        };

        let vocab = self.model.vocab();
        let mut batch = LlamaBatch::new(1, 1);
        let mut stream = Utf8Stream::default();
        let mut output_tokens = 0u32;
        let mut ttft = None;
        // The caller acts on each line while we wait; that is not our time.
        let mut callback = Duration::ZERO;
        while output_tokens < request.max_tokens {
            let token = sampler.sample(&ctx, -1);
            if vocab.is_eog(token) {
                break;
            }
            output_tokens += 1;
            ttft.get_or_insert_with(|| start.elapsed());
            let bytes = vocab.token_to_piece(token, false, None);
            if let Some(text) = stream.push(&bytes) {
                let called = Instant::now();
                let flow = on_text(&text);
                callback += called.elapsed();
                if flow.is_break() {
                    break;
                }
            }
            batch.clear();
            batch
                .add(token, n_past, &[0], true)
                .map_err(|e| backend_err("batch")(&e))?;
            ctx.decode(&mut batch)
                .map_err(|e| backend_err("decode")(&e))?;
            n_past += 1;
        }
        let total = start.elapsed().saturating_sub(callback);
        if let Some(rest) = stream.finish() {
            let _ = on_text(&rest);
        }
        Ok(GenStats {
            prompt_tokens,
            output_tokens,
            time_to_first_token: ttft,
            total,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_model_file_is_an_error() {
        let r = LocalModel::load(LocalModelConfig::new("/nonexistent/model.gguf"));
        assert!(matches!(r, Err(ModelError::Backend(_))));
    }

    fn test_model() -> Option<LocalModel> {
        let path = std::env::var("JUVO_TEST_MODEL").ok()?;
        let mut cfg = LocalModelConfig::new(path);
        cfg.context_tokens = 2048;
        Some(LocalModel::load(cfg).expect("load test model"))
    }

    /// Runs a real model. Manual:
    /// `JUVO_TEST_MODEL=/path/model.gguf cargo test -p juvo-llm local_model_smoke -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a GGUF model file; run manually"]
    fn local_model_smoke() {
        let m = test_model().expect("set JUVO_TEST_MODEL");
        let mut out = String::new();
        let mut req = GenRequest::new(
            "You are a helpful assistant.",
            "Say hello in one short sentence.",
        );
        req.max_tokens = 32;
        let stats = m
            .generate(&req, &mut |t| {
                out.push_str(t);
                ControlFlow::Continue(())
            })
            .unwrap();
        assert!(!out.trim().is_empty());
        assert!(stats.output_tokens > 0 && stats.time_to_first_token.is_some());

        // Grammar-constrained output must match exactly.
        let mut req = GenRequest::new("Answer with yes or no.", "Is the sky blue?");
        req.grammar = Some(r#"root ::= "yes" | "no""#.into());
        req.max_tokens = 4;
        let mut ans = String::new();
        m.generate(&req, &mut |t| {
            ans.push_str(t);
            ControlFlow::Continue(())
        })
        .unwrap();
        assert!(ans == "yes" || ans == "no", "grammar output {ans:?}");

        // Early stop.
        let mut pieces = 0;
        let mut req = GenRequest::new("", "Count from 1 to 100.");
        req.max_tokens = 200;
        let s = m
            .generate(&req, &mut |_| {
                pieces += 1;
                if pieces >= 3 {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            })
            .unwrap();
        assert!(s.output_tokens <= 4);

        // Context overflow is detected up front.
        let mut req = GenRequest::new("", "x ".repeat(3000));
        req.max_tokens = 16;
        assert_eq!(
            m.generate(&req, &mut |_| ControlFlow::Continue(())),
            Err(ModelError::ContextOverflow)
        );
        eprintln!(
            "smoke ok: {} prompt tokens, ttft {:?}, {:.1} tok/s",
            stats.prompt_tokens,
            stats.time_to_first_token.unwrap(),
            stats.tokens_per_second()
        );
    }

    /// A kept prefix must not change what the model writes, only how fast.
    /// Manual: `JUVO_TEST_MODEL=… cargo test -p juvo-llm kept_prefix_smoke -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a GGUF model file; run manually"]
    fn kept_prefix_smoke() {
        let m = test_model().expect("set JUVO_TEST_MODEL");
        let system = "You are a careful assistant. ".repeat(40);
        let ask = |m: &LocalModel, q: &str| {
            let mut req = GenRequest::new(system.clone(), q);
            req.max_tokens = 24;
            let mut out = String::new();
            let stats = m
                .generate(&req, &mut |t| {
                    out.push_str(t);
                    ControlFlow::Continue(())
                })
                .unwrap();
            (out, stats.time_to_first_token.unwrap())
        };
        let fresh = |q: &str| {
            m.prefixes.lock().unwrap().clear();
            ask(&m, q)
        };
        for q in ["Name three colours.", "What is two plus two?"] {
            let (cold, cold_time) = fresh(q);
            let (warm, warm_time) = ask(&m, q);
            assert_eq!(cold, warm);
            eprintln!("first token: {cold_time:?} cold, {warm_time:?} with the kept prefix");
        }
        assert_eq!(m.prefixes.lock().unwrap().len(), 1);
    }

    /// The planner grammar loads in llama.cpp and every constrained line parses.
    /// Manual: `JUVO_TEST_MODEL=… cargo test -p juvo-llm planner_grammar_smoke -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a GGUF model file; run manually"]
    fn planner_grammar_smoke() {
        use juvo_core::brain::planner::{plan, PlanEvent, PlanInput};
        let m = test_model().expect("set JUVO_TEST_MODEL");
        let mut input = PlanInput::new(
            "Type Priya into the name field and save",
            "[1] textfield \"Name\"\n[2] secure_field \"Password\"\n[3] button \"Save\"\n",
        );
        input.max_tokens = 120;
        let mut events = Vec::new();
        let out = plan(&m, &input, true, &mut |e| {
            events.push(e);
            ControlFlow::Continue(())
        })
        .unwrap();
        assert!(!events.is_empty(), "no actions produced");
        assert!(
            events.iter().all(|e| !matches!(e, PlanEvent::Invalid(_))),
            "{events:?}"
        );
        eprintln!(
            "planner smoke: {} actions, ttft {:?}",
            out.actions, out.stats.time_to_first_token
        );
    }
}
