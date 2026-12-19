//! The app's brain: one conductor on the real operating system. Requests
//! come from speech (see `listening`) or the window; progress goes to the
//! Juvo Bar as `task` events.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use juvo_core::brain::conductor::{Conductor, ConductorSettings, ModelSource, TaskUpdate};
use juvo_core::brain::model::Model;
use juvo_core::hardware;
use juvo_core::mode::Mode;
use juvo_core::models::{Downloader, Manifest, ModelRole};
use juvo_core::platform::OsPlatform;
use juvo_core::providers::{connect_planner, Destination};
use juvo_core::settings::{MotionPreference, Settings};
use juvo_core::stop::StopToken;
use juvo_core::voice::{spoken, Speaker, SystemSpeaker};
use juvo_llm::{LocalModel, LocalModelConfig};
use tauri::{AppHandle, Emitter, Manager, State};

const EVENT: &str = "task";
const NO_MODEL: &str =
    "Juvo's planning model is not installed yet, so it can only do simple commands such as opening an app.";

/// Spoken replies: results and questions said out loud by the system's
/// voice, when the user has switched that on.
pub struct Spoken {
    speaker: SystemSpeaker,
    on: AtomicBool,
}

impl Spoken {
    pub fn new(on: bool) -> Self {
        Self {
            speaker: SystemSpeaker::new(),
            on: AtomicBool::new(on),
        }
    }

    fn hear(&self, update: &TaskUpdate) {
        // A stop or the user taking over also ends what is being said.
        if matches!(update, TaskUpdate::Stopped | TaskUpdate::Paused) {
            self.speaker.stop();
        }
        if self.on.load(Ordering::SeqCst) {
            if let Some(text) = spoken(update) {
                self.speaker.say(&text);
            }
        }
    }

    /// Juvo is saying something right now.
    pub fn is_speaking(&self) -> bool {
        self.speaker.is_speaking()
    }

    /// Juvo goes quiet when the user starts to talk.
    pub fn hush(&self) {
        self.speaker.stop();
    }
}

/// Switches spoken replies on or off, and keeps the choice.
#[tauri::command]
pub fn spoken_set(app: AppHandle, voice: State<'_, Spoken>, on: bool) -> Result<bool, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|_| "The settings folder was not found.")?;
    let mut settings = crate::accounts::load_settings(&app);
    settings.voice.tts_enabled = on;
    juvo_core::settings::SettingsStore::new(dir)
        .save(&settings)
        .map_err(|_| "The settings could not be saved.")?;
    voice.on.store(on, Ordering::SeqCst);
    if !on {
        voice.speaker.stop();
    }
    Ok(on)
}

/// Says one line, so the user hears the voice before choosing.
#[tauri::command]
pub fn spoken_sample(voice: State<'_, Spoken>) {
    voice.speaker.say("Hello, I am Juvo. This is how I sound.");
}

/// Kept for the life of the app. Empty if the conductor could not start.
pub struct Brain(Option<Conductor>);

/// Where downloaded models live: `JUVO_MODELS_DIR` for development,
/// otherwise the app's data folder.
pub fn models_dir(app: &AppHandle) -> Option<PathBuf> {
    std::env::var_os("JUVO_MODELS_DIR")
        .map(PathBuf::from)
        .or_else(|| app.path().app_data_dir().ok().map(|d| d.join("models")))
}

/// Loads the installed planner model for this machine's tier.
fn load_planner(root: Option<PathBuf>) -> Result<Arc<dyn Model>, String> {
    let root = root.ok_or(NO_MODEL)?;
    let manifest = Manifest::bundled().map_err(|_| NO_MODEL)?;
    let downloads = Downloader::new(&root, StopToken::new());
    let tier = hardware::tier_for(&hardware::detect());
    // Only the weights are needed: the planner reads element lists.
    let installed = |m: &juvo_core::models::ModelEntry| {
        m.weights()
            .is_some_and(|w| downloads.model_dir(m).join(&w.name).is_file())
    };
    let entry = manifest
        .installed_choice(ModelRole::Planner, tier, installed)
        .ok_or(NO_MODEL)?;
    let weights = entry.weights().ok_or(NO_MODEL)?;
    let mut config = LocalModelConfig::new(downloads.model_dir(entry).join(&weights.name));
    if let Some(tokens) = entry.context_tokens {
        // The whole window is rarely needed and costs memory.
        config.context_tokens = tokens.min(16_384);
    }
    let model = LocalModel::load(config)
        .map_err(|_| "Juvo's planning model could not be loaded.".to_owned())?;
    Ok(Arc::new(model))
}

/// The planner the user chose, kept until the choice changes: their own
/// account or program (see `accounts`), otherwise Juvo's model on this
/// computer. Never falls back from one to the other by itself.
fn planner_source(app: AppHandle, root: Option<PathBuf>) -> ModelSource {
    let kept: Mutex<Option<(String, Arc<dyn Model>)>> = Mutex::new(None);
    Box::new(move || {
        let settings = crate::accounts::load_settings(&app);
        let choice = settings.models.planner.as_ref().map(|id| {
            let model = settings.cloud.providers.iter().find(|p| p.id() == *id);
            format!(
                "{id} {:?}",
                model.map(|p| (&p.model, p.send_screenshots, p.enabled))
            )
        });
        let key = choice.unwrap_or_default();
        let mut kept = kept.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, model)) = kept.as_ref().filter(|(k, _)| *k == key) {
            return Ok(model.clone());
        }
        let accounts = app.state::<crate::accounts::Accounts>();
        let connection =
            connect_planner(&settings, accounts.secrets.as_ref(), &accounts.chatgpt)
                .map_err(|e| format!("Juvo could not use the model you chose: {e}. See Setup."))?;
        let (model, cloud): (Arc<dyn Model>, Option<String>) = match connection {
            Some(c) => {
                let label = match &c.destination {
                    Destination::ThisDevice => None,
                    Destination::Cloud(name) => Some(name.clone()),
                    Destination::LocalServer(name) => Some(format!("{name} on this device")),
                    Destination::Network(host) => Some(format!("{host} on your network")),
                };
                (Arc::from(c.model), label)
            }
            None => (load_planner(root.clone())?, None),
        };
        let _ = app.emit(EVENT, TaskUpdate::Destination { cloud });
        *kept = Some((key, model.clone()));
        Ok(model)
    })
}

fn conductor_settings(settings: &Settings) -> ConductorSettings {
    ConductorSettings {
        mode: settings.modes.default_mode,
        autopilot_allowed: settings.modes.autopilot_allowed,
        private_app: settings.privacy.private_window_app.clone(),
        limits: settings.safety.clone(),
        // With reduced motion the halo shows without the pause before a step.
        halo: if settings.ui.motion == MotionPreference::Reduce {
            Duration::ZERO
        } else {
            ConductorSettings::default().halo
        },
        ..ConductorSettings::default()
    }
}

impl Brain {
    pub fn start(app: &AppHandle, settings: &Settings) -> Self {
        let overlay = crate::overlay::TauriOverlay::new(app.clone());
        let platform = Arc::new(OsPlatform::new(Box::new(overlay)));
        let root = models_dir(app);
        let model = planner_source(app.clone(), root);
        let audit = crate::activity::log(app);
        let ui = app.clone();
        let conductor = Conductor::start(
            platform,
            model,
            conductor_settings(settings),
            audit,
            move |update| {
                if let Some(voice) = ui.try_state::<Spoken>() {
                    voice.hear(&update);
                }
                crate::notes::observe(&ui, &update);
                let _ = ui.emit(EVENT, update);
            },
        );
        Self(conductor.ok())
    }

    /// Private Window: one app only, or `None` for every app.
    pub fn set_private_app(&self, app: Option<juvo_core::platform::AppId>) {
        if let Some(c) = &self.0 {
            c.set_private_app(app);
        }
    }

    /// What the user asked Juvo to remember, for the planner.
    pub fn set_notes(&self, notes: Vec<String>) {
        if let Some(c) = &self.0 {
            c.set_notes(notes);
        }
    }

    /// The user's recent requests, for the planner.
    pub fn set_recent(&self, recent: Vec<String>) {
        if let Some(c) = &self.0 {
            c.set_recent(recent);
        }
    }

    /// The user's saved skills, for the conductor to replay.
    pub fn set_skills(&self, skills: Vec<juvo_core::skills::Skill>) {
        if let Some(c) = &self.0 {
            c.set_skills(skills);
        }
    }

    /// The task just finished, as a skill with this name.
    pub fn skill_from_offer(&self, name: &str) -> Option<juvo_core::skills::Skill> {
        self.0.as_ref()?.skill_from_offer(name).ok()
    }

    /// What the user asked, spoken or typed.
    pub fn request(&self, text: &str) {
        if let Some(c) = &self.0 {
            c.request(text);
        }
    }
}

/// A request typed into the window.
#[tauri::command]
pub fn ask(app: AppHandle, brain: State<'_, Brain>, text: String) {
    // "Remember …" is kept as a note, not carried out as a task.
    if !crate::notes::take(&app, &text) {
        brain.request(&text);
    }
}

/// The confirm card's buttons.
#[tauri::command]
pub fn answer_confirm(brain: State<'_, Brain>, yes: bool) {
    if let Some(c) = &brain.0 {
        c.answer(yes);
    }
}

#[tauri::command]
pub fn resume_task(brain: State<'_, Brain>) {
    if let Some(c) = &brain.0 {
        c.resume();
    }
}

#[tauri::command]
pub fn stop_task(brain: State<'_, Brain>) {
    if let Some(c) = &brain.0 {
        c.stop();
    }
}

#[tauri::command]
pub fn set_mode(brain: State<'_, Brain>, mode: Mode) {
    if let Some(c) = &brain.0 {
        c.set_mode(mode);
    }
}

/// The mode Juvo is in now, for a page that has just opened.
#[tauri::command]
pub fn current_mode(brain: State<'_, Brain>) -> Option<Mode> {
    brain.0.as_ref().map(Conductor::mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_carry_over() {
        let mut s = Settings::default();
        s.modes.default_mode = Mode::Preview;
        s.safety.max_steps = 7;
        let c = conductor_settings(&s);
        assert_eq!(
            (c.mode, c.autopilot_allowed, c.limits.max_steps),
            (Mode::Preview, false, 7)
        );
    }

    #[test]
    fn without_models_the_user_is_told_what_still_works() {
        let none = load_planner(Some(std::env::temp_dir().join("juvo-no-models-here")));
        assert_eq!(none.err().as_deref(), Some(NO_MODEL));
        assert_eq!(load_planner(None).err().as_deref(), Some(NO_MODEL));
    }
}
