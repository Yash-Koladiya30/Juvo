//! One streaming request loop for every provider. What differs between them
//! (paths, request and event shapes) is behind [`Api`].

use std::ops::ControlFlow;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::http::{Failure, Http};
use super::image::jpeg_base64;
use super::stream::{Events, Framing, ThinkFilter};
use crate::brain::model::{GenRequest, GenStats, Model, ModelError};

/// Some providers take no length limit, so Juvo stops a runaway answer here.
const MAX_BYTES_PER_TOKEN: usize = 16;

/// Extra tries when a provider is briefly overloaded.
const RETRIES: u32 = 2;

/// What one event added to the answer.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Reply {
    pub text: String,
    pub prompt_tokens: Option<u32>,
    pub output_tokens: Option<u32>,
    /// The provider said the answer is complete.
    pub finished: bool,
}

pub(super) trait Api: Send + Sync {
    fn framing(&self) -> Framing;
    fn path(&self) -> String;
    /// `images` are base64 JPEGs.
    fn body(&self, request: &GenRequest, images: &[String]) -> Value;
    /// Top-level fields that only tune the answer. They are left out when a
    /// server does not know them.
    fn optional_fields(&self) -> &'static [&'static str] {
        &[]
    }
    fn read(&self, event: &Value, reply: &mut Reply) -> Result<(), ModelError>;
}

/// A model on a server, behind Juvo's [`Model`] interface.
pub struct RemoteModel {
    name: String,
    vision: bool,
    http: Http,
    api: Box<dyn Api>,
    /// Optional fields this server turned down.
    left_out: Mutex<Vec<&'static str>>,
    retry_delay: Duration,
}

impl RemoteModel {
    pub(super) fn new(name: String, vision: bool, http: Http, api: Box<dyn Api>) -> Self {
        Self {
            name,
            vision,
            http,
            api,
            left_out: Mutex::new(Vec::new()),
            retry_delay: Duration::from_millis(500),
        }
    }

    #[cfg(test)]
    pub(super) fn with_retry_delay(mut self, delay: Duration) -> Self {
        self.retry_delay = delay;
        self
    }

    fn left_out(&self) -> std::sync::MutexGuard<'_, Vec<&'static str>> {
        self.left_out.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Optional fields to drop after a server refused `body`.
    fn suspects(&self, body: &Value, failure: &Failure) -> Vec<&'static str> {
        let sent: Vec<&'static str> = self
            .api
            .optional_fields()
            .iter()
            .copied()
            .filter(|f| body.get(f).is_some())
            .collect();
        match &failure.field {
            // Naming a field Juvo cannot do without leaves nothing to try.
            // It may name a part of a field, as in "reasoning.effort".
            Some(named) => {
                let top = named.split(['.', '[']).next().unwrap_or(named);
                sent.into_iter().filter(|f| top == *f).collect()
            }
            None => sent,
        }
    }

    fn open(&self, request: &GenRequest) -> Result<impl std::io::BufRead + '_, ModelError> {
        let images: Vec<String> = if self.vision {
            request.images.iter().filter_map(jpeg_base64).collect()
        } else {
            Vec::new()
        };
        let mut body = self.api.body(request, &images);
        let path = self.api.path();
        let mut tries = 0;
        loop {
            if let Some(fields) = body.as_object_mut() {
                for f in self.left_out().iter() {
                    fields.remove(*f);
                }
            }
            let failure = match self.http.stream(&path, &body) {
                Ok(reader) => return Ok(reader),
                Err(f) => f,
            };
            if failure.is_bad_request() {
                let suspects = self.suspects(&body, &failure);
                if !suspects.is_empty() {
                    self.left_out().extend(suspects);
                    continue;
                }
            }
            if !failure.is_brief() || tries >= RETRIES {
                return Err(failure.error);
            }
            tries += 1;
            std::thread::sleep(self.retry_delay * tries);
        }
    }
}

impl Model for RemoteModel {
    fn name(&self) -> &str {
        &self.name
    }

    fn supports_vision(&self) -> bool {
        self.vision
    }

    /// `request.grammar` cannot be enforced here; the planner checks every
    /// line anyway and asks once for a repair.
    fn generate(
        &self,
        request: &GenRequest,
        on_text: &mut dyn FnMut(&str) -> ControlFlow<()>,
    ) -> Result<GenStats, ModelError> {
        let start = Instant::now();
        let mut in_callback = Duration::ZERO;
        let mut stats = GenStats::default();
        let mut think = ThinkFilter::default();
        let mut events = Events::new(self.open(request)?, self.api.framing());
        let mut finished = false;

        let mut hand_over = |text: &str, stats: &mut GenStats| {
            if text.is_empty() {
                return ControlFlow::Continue(());
            }
            stats
                .time_to_first_token
                .get_or_insert_with(|| start.elapsed());
            let begin = Instant::now();
            let flow = on_text(text);
            in_callback += begin.elapsed();
            flow
        };

        let mut stopped = false;
        let mut left = request.max_tokens as usize * MAX_BYTES_PER_TOKEN;
        while let Some(data) = events.next().map_err(|e| self.http.read_error(&e))? {
            if data.trim() == "[DONE]" {
                finished = true;
                break;
            }
            let event: Value = serde_json::from_str(&data).map_err(|_| {
                ModelError::Backend("the server's answer was not understood".into())
            })?;
            let mut reply = Reply::default();
            self.api.read(&event, &mut reply)?;
            stats.prompt_tokens = reply.prompt_tokens.unwrap_or(stats.prompt_tokens);
            stats.output_tokens = reply.output_tokens.unwrap_or(stats.output_tokens);
            finished |= reply.finished;
            let text = think.push(&reply.text);
            let too_much = text.len() > left;
            left = left.saturating_sub(text.len());
            if hand_over(&text, &mut stats).is_break() || too_much {
                stopped = true;
                break;
            }
        }
        if !stopped {
            if !finished {
                return Err(ModelError::Unreachable(self.http.base().host().to_owned()));
            }
            let _ = hand_over(&think.finish(), &mut stats);
        }
        stats.total = start.elapsed().saturating_sub(in_callback);
        Ok(stats)
    }
}

/// Reads a token count.
pub(super) fn count(v: &Value) -> Option<u32> {
    v.as_u64().and_then(|n| u32::try_from(n).ok())
}

#[cfg(test)]
mod tests;
