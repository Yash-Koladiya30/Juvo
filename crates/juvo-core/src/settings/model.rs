//! The settings data model and its defaults (SPEC §4, §5, §6, §10).
//!
//! Every struct uses `#[serde(default)]` so a file written by an older Juvo
//! that lacks newer fields still loads, with defaults filled in.
//!
//! Secrets (API keys) are never part of settings: they live in the OS
//! keychain via `platform::SecretStore`.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::mode::Mode;
use crate::platform::AppId;

/// Settings schema version written by this build.
pub const CURRENT_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub general: General,
    pub modes: Modes,
    pub safety: Safety,
    pub privacy: Privacy,
    pub models: Models,
    pub cloud: Cloud,
    pub voice: Voice,
    pub ui: Ui,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            general: General::default(),
            modes: Modes::default(),
            safety: Safety::default(),
            privacy: Privacy::default(),
            models: Models::default(),
            cloud: Cloud::default(),
            voice: Voice::default(),
            ui: Ui::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeechLanguage {
    English,
    Hindi,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// Push-to-talk / open-bar hotkey, e.g. `Ctrl+Space`.
    pub hotkey: String,
    pub wake_word_enabled: bool,
    /// 0.0 (fewest false wakes) to 1.0 (most sensitive).
    pub wake_sensitivity: f32,
    pub speech_languages: Vec<SpeechLanguage>,
    /// UI locale: en-US, en-GB, en-CA, en-IN or hi-IN.
    pub ui_locale: String,
    /// Ask once a day whether a newer Juvo exists. Off by default: Juvo
    /// makes no request the user did not ask for.
    pub update_check_daily: bool,
}

impl Default for General {
    fn default() -> Self {
        Self {
            hotkey: "Ctrl+Space".into(),
            wake_word_enabled: true,
            wake_sensitivity: 0.5,
            speech_languages: vec![SpeechLanguage::English, SpeechLanguage::Hindi],
            ui_locale: "en-US".into(),
            update_check_daily: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Modes {
    pub default_mode: Mode,
    /// Autopilot (real mouse/keyboard) must be switched on explicitly.
    pub autopilot_allowed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Safety {
    /// No longer used: the confirm card waits for an answer, with no
    /// countdown (owner's decision, 2026-12-19). Kept so settings files that
    /// have it load unchanged.
    pub confirm_countdown_secs: u32,
    pub max_steps: u32,
    pub max_replans: u32,
    pub task_timeout_secs: u32,
    /// Two Esc presses within this window stop everything.
    pub stop_double_esc_ms: u32,
}

impl Default for Safety {
    fn default() -> Self {
        Self {
            confirm_countdown_secs: 10,
            max_steps: 40,
            max_replans: 5,
            task_timeout_secs: 300,
            stop_double_esc_ms: 600,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Privacy {
    /// When set, Juvo sees and acts only in this app (Private Window mode).
    pub private_window_app: Option<AppId>,
    pub audit_retention_days: u32,
    /// Off by default; Juvo has no telemetry unless the user opts in.
    pub telemetry: bool,
    /// Opt-in crash reports without screen, text or audio content.
    pub crash_reports: bool,
    /// Keep the user's last few requests so later ones can refer to them.
    /// On by default (the owner's decision, 2026-12-18); the user can
    /// switch it off and delete what was kept.
    pub remember_recent: bool,
}

impl Default for Privacy {
    fn default() -> Self {
        Self {
            private_window_app: None,
            audit_retention_days: 30,
            telemetry: false,
            crash_reports: false,
            remember_recent: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HardwareTier {
    T1,
    T2,
    T3,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Models {
    /// `None` = auto-detect.
    pub tier_override: Option<HardwareTier>,
    /// Unload local models after this many idle seconds.
    pub idle_unload_secs: u32,
    /// Which model plans: a [`CloudProvider::id`], or `None` for Juvo's own.
    pub planner: Option<String>,
    /// Who turns speech into text: a [`CloudProvider::id`], [`SYSTEM_SPEECH`]
    /// for the computer's own recogniser, or `None` for Juvo's model on this
    /// computer.
    pub speech: Option<String>,
}

/// [`Models::speech`] for the computer's own recogniser (Apple's, on this
/// Mac only). No provider id has this form.
pub const SYSTEM_SPEECH: &str = "system";

impl Default for Models {
    fn default() -> Self {
        Self {
            tier_override: None,
            idle_unload_secs: 300,
            planner: None,
            speech: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloudProviderKind {
    OpenAi,
    /// The user's ChatGPT plan, through "Sign in with ChatGPT". No API key.
    ChatGpt,
    /// The user's ChatGPT plan through the Codex app on their computer,
    /// which keeps its own sign-in. No API key, no address.
    Codex,
    Anthropic,
    Gemini,
    Ollama,
    LmStudio,
    /// Any other server that speaks OpenAI's chat format: Jan, llama.cpp,
    /// vLLM, a company gateway. Always has a `base_url`.
    OpenAiCompatible,
}

impl CloudProviderKind {
    fn id(self) -> &'static str {
        match self {
            CloudProviderKind::OpenAi => "openai",
            CloudProviderKind::ChatGpt => "chatgpt",
            CloudProviderKind::Codex => "codex",
            CloudProviderKind::Anthropic => "anthropic",
            CloudProviderKind::Gemini => "gemini",
            CloudProviderKind::Ollama => "ollama",
            CloudProviderKind::LmStudio => "lm_studio",
            CloudProviderKind::OpenAiCompatible => "openai_compatible",
        }
    }
}

/// One optional model provider: a cloud service or a server on this computer
/// or network. The API key is not here: it is stored in the keychain under
/// [`CloudProvider::secret_key`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudProvider {
    pub kind: CloudProviderKind,
    pub enabled: bool,
    /// `None` = the provider's usual address.
    pub base_url: Option<String>,
    pub model: Option<String>,
    /// When false, only element lists and text are sent, never screenshots.
    #[serde(default = "yes")]
    pub send_screenshots: bool,
}

fn yes() -> bool {
    true
}

impl CloudProvider {
    /// Names this provider in settings and the keychain. A custom address is
    /// part of it, so changing the address also leaves the old key behind: a
    /// key is only ever sent to the server it was entered for.
    pub fn id(&self) -> String {
        let kind = self.kind.id();
        match &self.base_url {
            None => kind.to_owned(),
            Some(url) => {
                let url = url.trim().trim_end_matches('/').to_ascii_lowercase();
                let hash = Sha256::digest(url.as_bytes());
                let short: String = hash.iter().take(8).map(|b| format!("{b:02x}")).collect();
                format!("{kind}.{short}")
            }
        }
    }

    /// Keychain entry name for this provider's API key.
    pub fn secret_key(&self) -> String {
        format!("cloud.{}.api_key", self.id())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Cloud {
    /// Master switch for anything that leaves this computer. Off by default.
    /// Servers on this computer only need their own `enabled`.
    pub enabled: bool,
    pub providers: Vec<CloudProvider>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Voice {
    /// Optional local text-to-speech. Off by default.
    pub tts_enabled: bool,
    /// Live: Juvo keeps listening and takes anything said as a request, with
    /// no key and no "Hey Juvo". Off by default; kept until switched off.
    pub live: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionPreference {
    /// Follow the OS reduce-motion setting.
    #[default]
    System,
    Reduce,
    Full,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ui {
    pub motion: MotionPreference,
    /// Last Juvo Bar position (logical x, y), if the user dragged it.
    pub bar_position: Option<(i32, i32)>,
    /// Juvo's Spark rides beside the mouse pointer while Juvo runs. On by
    /// default (the owner's choice); the pointer's place is never kept.
    pub spark_follows_pointer: bool,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            motion: MotionPreference::default(),
            bar_position: None,
            spark_follows_pointer: true,
        }
    }
}
