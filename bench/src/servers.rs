//! Benchmarks on models Juvo does not ship: servers on this computer and
//! cloud services.

use std::error::Error;
use std::fmt::Write;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use juvo_core::brain::model::Model;
use juvo_core::platform::keychain::KeychainSecretStore;
use juvo_core::platform::Secret;
use juvo_core::providers::chatgpt::{ChatGpt, MANAGE_USAGE_URL};
use juvo_core::providers::discover::Found;
use juvo_core::providers::{connect, connect_chatgpt, list_chatgpt_models};
use juvo_core::settings::{CloudProvider, CloudProviderKind as Kind};
use juvo_core::stop::StopToken;

/// The provider's kind and where a developer's key for it usually is.
fn kind(provider: &str) -> Option<(Kind, Option<&'static str>)> {
    Some(match provider {
        "ollama" => (Kind::Ollama, None),
        "lm-studio" => (Kind::LmStudio, None),
        "server" => (Kind::OpenAiCompatible, None),
        "anthropic" => (Kind::Anthropic, Some("ANTHROPIC_API_KEY")),
        "openai" => (Kind::OpenAi, Some("OPENAI_API_KEY")),
        "gemini" => (Kind::Gemini, Some("GEMINI_API_KEY")),
        "chatgpt" => (Kind::ChatGpt, None),
        _ => return None,
    })
}

/// The same sign-in the app uses.
fn chatgpt() -> Arc<ChatGpt> {
    Arc::new(ChatGpt::new(Arc::new(KeychainSecretStore::default())))
}

fn plan() -> CloudProvider {
    CloudProvider {
        kind: Kind::ChatGpt,
        enabled: true,
        base_url: None,
        model: None,
        send_screenshots: false,
    }
}

/// Opens an address in the user's browser.
fn open_in_browser(url: &str) {
    let mut command = if cfg!(target_os = "windows") {
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        Command::new("open")
    };
    let _ = command.arg(url).status();
}

/// "Sign in with ChatGPT" in the browser. Returns what to tell the user.
pub fn sign_in(other_account: bool) -> Result<String, Box<dyn Error>> {
    let chatgpt = chatgpt();
    let pending = chatgpt.begin_sign_in(other_account)?;
    eprintln!(
        "Finish the sign-in in your browser. If it did not open, go to:\n{}",
        pending.url()
    );
    open_in_browser(pending.url());
    let account = pending.finish(&StopToken::new(), Duration::from_secs(300))?;
    let mut out = format!(
        "signed in{}; requests now use your ChatGPT plan\nsee or limit what Juvo uses: {MANAGE_USAGE_URL}\nmodels in your plan:\n",
        account.email.map(|e| format!(" as {e}")).unwrap_or_default()
    );
    for m in list_chatgpt_models(&plan(), &chatgpt, true)? {
        let _ = writeln!(out, "  chatgpt/{:<24} {}", m.id, m.name);
    }
    Ok(out)
}

pub fn sign_out() -> Result<String, Box<dyn Error>> {
    Ok(if chatgpt().sign_out()?.confirmed {
        "signed out\n".into()
    } else {
        format!("signed out here, but OpenAI could not be told; disconnect Juvo at {MANAGE_USAGE_URL}\n")
    })
}

pub fn connect_to(
    provider: &str,
    model: &str,
    url: Option<&str>,
) -> Result<Box<dyn Model>, Box<dyn Error>> {
    let (kind, key_name) = kind(provider)
        .ok_or_else(|| format!("no provider {provider:?}; see `juvo-bench` for the list"))?;
    let settings = CloudProvider {
        kind,
        enabled: true,
        base_url: url.map(str::to_owned),
        model: Some(model.to_owned()),
        // The tasks run on invented screens without pictures.
        send_screenshots: false,
    };
    let key = key_name
        .and_then(|n| std::env::var(n).ok())
        .map(Secret::new);
    // Naming a cloud model on the command line is the permission; the tasks
    // hold nothing of the user's.
    let connection = if kind == Kind::ChatGpt {
        connect_chatgpt(&settings, &chatgpt(), true)?
    } else {
        connect(&settings, key.as_ref(), true)?
    };
    eprintln!("{model} {}", connection.destination);
    Ok(Box::new(connection.model))
}

pub fn render(found: &[Found]) -> String {
    if found.is_empty() {
        return "no AI server is running on this computer\n".into();
    }
    let mut out = String::new();
    for f in found {
        let url = f.provider.base_url.as_deref().unwrap_or("usual address");
        let _ = writeln!(out, "{} ({url})", f.name);
        if f.needs_key {
            let _ = writeln!(out, "  needs an API key");
        }
        for m in &f.models {
            let pictures = if m.vision == Some(true) {
                ", reads pictures"
            } else {
                ""
            };
            let _ = writeln!(out, "  {:<40} {}{pictures}", m.id, m.destination);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use juvo_core::providers::{Destination, ModelInfo};

    #[test]
    fn shows_where_each_model_runs() {
        let model = |id: &str, destination| ModelInfo {
            id: id.into(),
            name: id.into(),
            vision: None,
            destination,
        };
        let found = Found {
            name: "Ollama".into(),
            provider: CloudProvider {
                kind: Kind::Ollama,
                enabled: false,
                base_url: None,
                model: None,
                send_screenshots: true,
            },
            models: vec![
                model("qwen:4b", Destination::LocalServer("Ollama".into())),
                model("big:cloud", Destination::Cloud("Ollama Cloud".into())),
            ],
            needs_key: false,
        };
        let text = render(&[found]);
        assert!(text.contains("→ Ollama on this device"));
        assert!(text.contains("→ Ollama Cloud"));
        assert!(render(&[]).contains("no AI server"));
    }

    #[test]
    fn unknown_providers_are_refused() {
        assert!(connect_to("chatgpt-app", "x", None).is_err());
    }
}
