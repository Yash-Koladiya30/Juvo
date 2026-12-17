//! A stand-in model that plays a task's reference solution. It finds element
//! numbers in the prompt exactly as a real model has to, so it also proves
//! the prompt carries enough information to solve the task.

use std::collections::VecDeque;
use std::ops::ControlFlow;
use std::sync::Mutex;

use juvo_core::brain::model::{GenRequest, GenStats, Model, ModelError};
use serde_json::json;

use crate::scenarios::Step;

pub struct Reference {
    turns: Mutex<VecDeque<&'static [Step]>>,
}

impl Reference {
    pub fn new(turns: &[&'static [Step]]) -> Self {
        Self {
            turns: Mutex::new(turns.iter().copied().collect()),
        }
    }
}

/// Finds the number of the element called `name` in the rendered list, e.g.
/// `[3] button "Send" (disabled) in "Toolbar"`.
fn find(prompt: &str, name: &str, container: Option<&str>) -> Result<u32, ModelError> {
    let name = format!(" \"{name}\"");
    let wanted = |line: &&str| {
        let Some((_, rest)) = line.split_once("] ") else {
            return false;
        };
        // Compare the element's own name, which follows its role directly.
        let Some(quote) = rest.find(" \"") else {
            return false;
        };
        rest[quote..].starts_with(&name)
            && !rest.starts_with("text ")
            && container.is_none_or(|c| rest.ends_with(&format!(" in \"{c}\"")))
    };
    prompt
        .lines()
        .find(wanted)
        .and_then(|l| l.strip_prefix('[')?.split(']').next()?.parse().ok())
        .ok_or_else(|| ModelError::Backend(format!("reference solution: no element{name}")))
}

fn action_line(step: &Step, prompt: &str) -> Result<String, ModelError> {
    let target = |n: &str, c: Option<&str>| find(prompt, n, c).map(|id| json!({ "id": id }));
    let action = match step {
        Step::Click(n) => json!({"act": "click", "target": target(n, None)?}),
        Step::ClickIn(n, c) => json!({"act": "click", "target": target(n, Some(c))?}),
        Step::Type(n, t) => json!({"act": "type", "target": target(n, None)?, "text": t}),
        Step::Key(keys) => json!({"act": "key", "keys": keys}),
        Step::ScrollDown(n) => {
            json!({"act": "scroll", "target": target(n, None)?, "direction": "down", "amount": 3})
        }
        Step::Open(app) => json!({"act": "open", "app": app}),
        Step::Say(t) => json!({"act": "say", "text": t}),
        Step::Done => json!({"act": "done", "summary": "Finished."}),
    };
    Ok(format!("{action}\n"))
}

impl Model for Reference {
    fn name(&self) -> &str {
        "reference"
    }

    fn supports_vision(&self) -> bool {
        false
    }

    fn generate(
        &self,
        request: &GenRequest,
        on_text: &mut dyn FnMut(&str) -> ControlFlow<()>,
    ) -> Result<GenStats, ModelError> {
        let steps = self
            .turns
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_front()
            .unwrap_or(&[Step::Done]);
        for step in steps {
            if on_text(&action_line(step, &request.prompt)?).is_break() {
                break;
            }
        }
        Ok(GenStats::default())
    }
}
