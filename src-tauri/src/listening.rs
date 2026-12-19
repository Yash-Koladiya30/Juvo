//! Hearing in the app: push-to-talk on the hotkey (a tap opens the Juvo Bar)
//! and the "Hey Juvo" wake word. Both turn speech into text with the local
//! speech model and tell the UI what Juvo hears. The UI turns the short
//! codes into words.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use juvo_core::ears::{
    Dictation, DictationEvent, HoldOnlyKey, HoldTiming, PushToTalk, SpeechToText, TalkEvent,
    TalkKey, TalkKeyAction, TalkKeys,
};
use juvo_core::hardware;
use juvo_core::models::{Downloader, Manifest, ModelRole};
use juvo_core::platform::{
    watch_talk_keys, GlobalHotkey, HotkeyState, OsHotkey, OsMicrophone, OsPermissions, OsSpeech,
    Permission, PermissionStatus, Permissions, PlatformError, PlatformResult, TALK_KEYS,
};
use juvo_core::providers::connect_speech;
use juvo_core::settings::secrets::provider_key;
use juvo_core::settings::Hotkey;
use juvo_core::settings::{SpeechLanguage, SYSTEM_SPEECH};
use juvo_core::stop::StopToken;
use juvo_core::wake::{
    strip_wake_phrase, AnySpeech, OnRequestOnly, WakeEvent, WakeListener, WakeTiming, WakeWord,
};
use juvo_speech::{LocalStt, LocalWake, SpeechModelFiles, WakeModelFiles};
use serde::Serialize;

use crate::brain::{models_dir, Brain};
use tauri::{AppHandle, Emitter, Manager, State};

const EVENT: &str = "listening";

/// Sent to the UI. Never holds audio. The user's own words are sent only
/// to be shown to them; they are never logged (so no `Debug` here).
#[derive(Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Update {
    /// Juvo now also listens for "Hey Juvo".
    WakeReady,
    /// Live: Juvo takes anything said as a request, with no wake word.
    LiveReady,
    /// Live was switched off.
    LiveOff,
    Listening,
    Level {
        level: f32,
    },
    /// What Juvo has made out so far, while the key is still held.
    Partial {
        text: String,
    },
    /// The key was released. `recognising` is false without a speech model.
    Heard {
        seconds: f64,
        recognising: bool,
    },
    /// The finished request.
    Said {
        text: String,
        language: Option<SpeechLanguage>,
    },
    NoSpeech,
    Cancelled,
    Failed {
        problem: Problem,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    MicrophonePermission,
    NoMicrophone,
    MicrophoneFailed,
    HotkeyTaken,
    HotkeyFailed,
    SpeechFailed,
}

/// What the UI shows before anything was said.
#[derive(Debug, Clone, Serialize)]
pub struct Status {
    hotkey: String,
    problem: Option<Problem>,
    talk_keys: TalkKeyNames,
    /// Live is on now.
    live: bool,
}

/// The keys that talk besides the talk key, by the names on the keyboard;
/// `None` where there is no such key or Juvo cannot watch it yet (macOS
/// needs Input Monitoring for it).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct TalkKeyNames {
    /// Held to talk (Fn, macOS only).
    hold: Option<&'static str>,
    /// Pressed twice to talk hands-free.
    twice: Option<&'static str>,
}

fn talk_key_names(watching: bool) -> TalkKeyNames {
    if !watching {
        return TalkKeyNames::default();
    }
    let has = |k| TALK_KEYS.contains(&k);
    TalkKeyNames {
        hold: has(TalkKey::Fn).then_some("Fn"),
        twice: has(TalkKey::RightOption).then_some(if cfg!(target_os = "macos") {
            "Right Option"
        } else {
            "Right Alt"
        }),
    }
}

/// Kept for the life of the app.
pub struct Listening {
    status: Status,
    hearing: Speech,
    talk: Option<PushToTalk>,
    /// Holds the key until the app ends.
    _hotkey: Option<OsHotkey>,
}

fn microphone_problem(e: &PlatformError) -> Problem {
    match e {
        PlatformError::PermissionDenied(_) => Problem::MicrophonePermission,
        PlatformError::NotFound(_) => Problem::NoMicrophone,
        _ => Problem::MicrophoneFailed,
    }
}

fn hotkey_problem(e: &PlatformError) -> Problem {
    match e {
        PlatformError::HotkeyTaken => Problem::HotkeyTaken,
        _ => Problem::HotkeyFailed,
    }
}

/// The "Hey Juvo" settings the app was started with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WakeSettings {
    pub enabled: bool,
    pub sensitivity: f32,
    /// Live was on when Juvo last ran: start with it on again.
    pub live: bool,
}

/// What push-to-talk, the wake word and the UI's commands share.
#[derive(Default)]
struct Hearing {
    /// The speech recogniser, once its model has loaded. Empty when no
    /// speech model is installed.
    dictation: Mutex<Option<Dictation>>,
    /// Listens for "Hey Juvo" while it exists.
    wake: Mutex<Option<WakeListener>>,
    /// The talk key is held: the wake word stays out of the way.
    key_held: AtomicBool,
    /// Speech goes to a service the user chose. It is then sent once, when
    /// the user has finished, never while they are still speaking.
    remote: AtomicBool,
    /// Live: anything said is a request; no wake word, no key.
    live: AtomicBool,
    /// The "Hey Juvo" settings, to go back to when Live is switched off.
    wake_settings: Mutex<Option<WakeSettings>>,
    /// Opened for one hands-free request (Right Option twice) when nothing
    /// else keeps the microphone open; closed when the request ends.
    once: Mutex<Option<WakeListener>>,
    /// Fn and Right Option are being watched.
    keys_watching: AtomicBool,
}

type Speech = Arc<Hearing>;

fn with_speech(speech: &Speech, f: impl FnOnce(&Dictation)) -> bool {
    let guard = speech.dictation.lock().unwrap_or_else(|e| e.into_inner());
    guard.as_ref().map(f).is_some()
}

fn cancel_wake(speech: &Speech) {
    if let Some(w) = speech
        .wake
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
    {
        w.cancel();
    }
    // A hands-free request: closing its microphone ends it.
    speech.once.lock().unwrap_or_else(|e| e.into_inner()).take();
}

/// Right Option twice: listen for one request now, and stop when the user
/// stops speaking, as after "Hey Juvo".
fn hands_free(app: &AppHandle, speech: &Speech) {
    if speech.key_held.load(Ordering::SeqCst) {
        return;
    }
    // Juvo stops talking when the user starts to.
    if let Some(voice) = app.try_state::<crate::brain::Spoken>() {
        voice.hush();
    }
    if let Some(w) = speech
        .wake
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
    {
        w.listen_now();
        return;
    }
    let mut once = speech.once.lock().unwrap_or_else(|e| e.into_inner());
    if once.is_some() {
        return;
    }
    let permissions = OsPermissions::new();
    let status = permissions
        .permission_status(Permission::Microphone)
        .unwrap_or(PermissionStatus::NotDetermined);
    if !status.is_usable() {
        if status == PermissionStatus::NotDetermined {
            // The user asked to talk, so now is the moment to ask.
            let _ = permissions.request_permission(Permission::Microphone);
        }
        let _ = app.emit(
            EVENT,
            Update::Failed {
                problem: Problem::MicrophonePermission,
            },
        );
        return;
    }
    let (ui, shared) = (app.clone(), speech.clone());
    let started = WakeListener::start(
        &OsMicrophone::new(),
        Box::new(OnRequestOnly),
        WakeTiming::default(),
        move |e| {
            let done = matches!(e, WakeEvent::Heard(_) | WakeEvent::Cancelled);
            on_wake(&ui, &shared, e);
            if done {
                // Closes the microphone.
                shared.once.lock().unwrap_or_else(|e| e.into_inner()).take();
            }
        },
        |_| {},
    );
    match started {
        Ok(listener) => {
            listener.listen_now();
            *once = Some(listener);
        }
        Err(e) => {
            let _ = app.emit(
                EVENT,
                Update::Failed {
                    problem: microphone_problem(&e),
                },
            );
        }
    }
}

/// Watches Fn and Right Option. macOS needs Input Monitoring for that; until
/// the user allows it, Juvo looks again every few seconds.
fn watch_keys(app: &AppHandle, speech: &Speech, hold_only: HoldOnlyKey) {
    let (app, speech) = (app.clone(), speech.clone());
    let _ = std::thread::Builder::new()
        .name("juvo-talk-keys-start".into())
        .spawn(move || loop {
            let keys = Mutex::new(TalkKeys::new());
            let (ui, shared, key) = (app.clone(), speech.clone(), hold_only.clone());
            let watched = watch_talk_keys(Box::new(move |event, at| {
                let action = keys
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .feed(event, at);
                match action {
                    Some(TalkKeyAction::Press(at)) => key.key(HotkeyState::Pressed, at),
                    Some(TalkKeyAction::Release(at)) => key.key(HotkeyState::Released, at),
                    Some(TalkKeyAction::Abort) => key.abort(),
                    Some(TalkKeyAction::HandsFree) => {
                        // Never on the keyboard's own thread: opening the
                        // microphone takes a moment.
                        let (ui, shared) = (ui.clone(), shared.clone());
                        let _ = std::thread::Builder::new()
                            .name("juvo-hands-free".into())
                            .spawn(move || hands_free(&ui, &shared));
                    }
                    None => {}
                }
            }));
            match watched {
                Ok(()) => {
                    speech.keys_watching.store(true, Ordering::SeqCst);
                    return;
                }
                Err(PlatformError::PermissionDenied(_)) => {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                }
                Err(_) => return,
            }
        });
}

fn update(event: &TalkEvent, recognising: bool) -> Option<Update> {
    Some(match event {
        TalkEvent::Tapped | TalkEvent::SoFar(_) => return None,
        TalkEvent::Listening => Update::Listening,
        TalkEvent::Level(level) => Update::Level { level: *level },
        TalkEvent::Heard(u) => Update::Heard {
            seconds: u.duration().as_secs_f64(),
            recognising,
        },
        TalkEvent::Cancelled => Update::Cancelled,
        TalkEvent::Failed(e) => Update::Failed {
            problem: microphone_problem(e),
        },
    })
}

/// What was said, without the wake phrase if the request began with it.
fn said(event: DictationEvent) -> Update {
    match event {
        DictationEvent::Partial(text) => Update::Partial {
            text: strip_wake_phrase(&text).to_owned(),
        },
        DictationEvent::Final(t) => match strip_wake_phrase(&t.text) {
            "" => Update::NoSpeech,
            text => Update::Said {
                text: text.to_owned(),
                language: t.language,
            },
        },
        DictationEvent::NoSpeech => Update::NoSpeech,
        DictationEvent::Failed(_) => Update::Failed {
            problem: Problem::SpeechFailed,
        },
    }
}

/// The installed speech model to use on this machine, if any.
fn speech_model(root: &Path) -> Option<(String, SpeechModelFiles)> {
    let manifest = Manifest::bundled().ok()?;
    let downloads = Downloader::new(root, StopToken::new());
    let tier = hardware::tier_for(&hardware::detect());
    let entry =
        manifest.installed_choice(ModelRole::SpeechToText, tier, |m| downloads.is_installed(m))?;
    let files = SpeechModelFiles::in_dir(&downloads.model_dir(entry)).ok()?;
    Some((entry.id.clone(), files))
}

/// The installed wake word model, if any.
fn wake_model(root: &Path) -> Option<WakeModelFiles> {
    let manifest = Manifest::bundled().ok()?;
    let downloads = Downloader::new(root, StopToken::new());
    let tier = hardware::tier_for(&hardware::detect());
    let entry =
        manifest.installed_choice(ModelRole::WakeWord, tier, |m| downloads.is_installed(m))?;
    WakeModelFiles::in_dir(&downloads.model_dir(entry)).ok()
}

fn on_wake(app: &AppHandle, speech: &Speech, event: WakeEvent) {
    // In Live, Juvo's own spoken reply must not come back as a request.
    let own_voice = speech.live.load(Ordering::SeqCst)
        && app
            .try_state::<crate::brain::Spoken>()
            .is_some_and(|v| v.is_speaking());
    if speech.key_held.load(Ordering::SeqCst) || own_voice {
        // Push-to-talk is in charge; forget what the wake word started.
        if event == WakeEvent::Woke {
            cancel_wake(speech);
        }
        return;
    }
    let update = match event {
        WakeEvent::Woke => Update::Listening,
        WakeEvent::Level(level) => Update::Level { level },
        WakeEvent::SoFar(u) => {
            with_speech(speech, |d| d.so_far(u));
            return;
        }
        WakeEvent::Heard(u) => {
            let seconds = u.duration().as_secs_f64();
            let recognising = with_speech(speech, |d| d.finish(u));
            Update::Heard {
                seconds,
                recognising,
            }
        }
        WakeEvent::Cancelled => {
            with_speech(speech, Dictation::cancel);
            Update::Cancelled
        }
    };
    let _ = app.emit(EVENT, update);
}

/// Opens the microphone with a detector that decides when a request
/// starts. The OS shows its microphone indicator from here on.
fn start_listener(
    app: &AppHandle,
    speech: &Speech,
    detector: Box<dyn WakeWord>,
    ready: Update,
) -> Option<()> {
    let allowed = OsPermissions::new()
        .permission_status(Permission::Microphone)
        .ok()?;
    if !allowed.is_usable() {
        // Asked for the first time the user holds the talk key.
        return None;
    }
    let (ui, shared) = (app.clone(), speech.clone());
    let listener = WakeListener::start(
        &OsMicrophone::new(),
        detector,
        WakeTiming::default(),
        move |e| on_wake(&ui, &shared, e),
        |_| {},
    )
    .ok()?;
    *speech.wake.lock().unwrap_or_else(|e| e.into_inner()) = Some(listener);
    let _ = app.emit(EVENT, ready);
    Some(())
}

/// Starts listening for "Hey Juvo", if its model is installed and the
/// microphone may be used.
fn start_wake(app: &AppHandle, speech: &Speech, sensitivity: f32) -> Option<()> {
    let files = wake_model(&models_dir(app)?)?;
    let wake = LocalWake::load(&files, sensitivity).ok()?;
    start_listener(app, speech, Box::new(wake), Update::WakeReady)
}

/// Live on: every thing said is a request. Live off: back to "Hey Juvo",
/// if the user has that on.
fn set_live(app: &AppHandle, speech: &Speech, on: bool) -> Result<bool, &'static str> {
    if on
        && speech
            .dictation
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_none()
    {
        return Err("Juvo cannot hear yet. Choose who hears you in Setup first.");
    }
    // Close the microphone before opening it the other way.
    speech.wake.lock().unwrap_or_else(|e| e.into_inner()).take();
    speech.live.store(false, Ordering::SeqCst);
    if on {
        start_listener(app, speech, Box::new(AnySpeech::new()), Update::LiveReady)
            .ok_or("Juvo may not use the microphone yet. Hold the talk key once and allow it.")?;
        speech.live.store(true, Ordering::SeqCst);
        return Ok(true);
    }
    let _ = app.emit(EVENT, Update::LiveOff);
    let wake = *speech
        .wake_settings
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(wake) = wake.filter(|w| w.enabled) {
        let _ = start_wake(app, speech, wake.sensitivity);
    }
    Ok(false)
}

/// What turns speech into text: the service the user chose, the computer's
/// own recogniser, or Juvo's model on this computer. A service is never
/// replaced by something else, nor something else by a service: if the
/// chosen one cannot be used, there is no speech until the user changes it
/// in Setup. Before Juvo's model is downloaded, the computer's own
/// recogniser hears instead, since it stays on this computer too.
fn recogniser(app: &AppHandle, speech: &Speech) -> Option<Arc<dyn SpeechToText>> {
    let settings = crate::accounts::load_settings(app);
    let languages = &settings.general.speech_languages;
    if settings.models.speech.as_deref() == Some(SYSTEM_SPEECH) {
        return system_speech(languages);
    }
    if let Some(id) = &settings.models.speech {
        let provider = settings.cloud.providers.iter().find(|p| p.id() == *id)?;
        let accounts = app.try_state::<crate::accounts::Accounts>()?;
        let key = provider_key(accounts.secrets.as_ref(), provider).ok()?;
        let stt = connect_speech(provider, key.as_ref(), settings.cloud.enabled).ok()?;
        speech.remote.store(true, Ordering::SeqCst);
        return Some(Arc::new(stt));
    }
    let local = models_dir(app)
        .and_then(|root| speech_model(&root))
        .and_then(|(id, files)| LocalStt::load(id, files).ok());
    match local {
        Some(stt) => Some(Arc::new(stt)),
        None => system_speech(languages),
    }
}

/// The computer's own recogniser, when it knows one of the user's languages
/// without the network.
fn system_speech(languages: &[SpeechLanguage]) -> Option<Arc<dyn SpeechToText>> {
    let os = OsSpeech::new();
    if os.languages(languages).is_empty() {
        return None;
    }
    Some(Arc::new(os))
}

/// Loads the speech models in the background, so the app opens at once.
fn load_speech(
    app: &AppHandle,
    languages: Vec<SpeechLanguage>,
    wake: WakeSettings,
    speech: &Speech,
) {
    let (app, speech) = (app.clone(), speech.clone());
    let _ = std::thread::Builder::new()
        .name("juvo-speech-load".into())
        .spawn(move || {
            let Some(stt) = recogniser(&app, &speech) else {
                return;
            };
            let ui = app.clone();
            let dictation = Dictation::start(stt, languages, move |e| {
                let update = said(e);
                let request = match &update {
                    Update::Said { text, .. } => Some(text.clone()),
                    _ => None,
                };
                let _ = ui.emit(EVENT, update);
                // Shown first, then acted on.
                if let (Some(text), Some(brain)) = (request, ui.try_state::<Brain>()) {
                    if !crate::notes::take(&ui, &text) {
                        brain.request(&text);
                    }
                }
            });
            let Ok(dictation) = dictation else { return };
            *speech.dictation.lock().unwrap_or_else(|e| e.into_inner()) = Some(dictation);
            *speech
                .wake_settings
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(wake);
            // Live, or the wake word, is only useful once requests can be
            // understood. Live that cannot start falls back to the wake word.
            if wake.live && set_live(&app, &speech, true).is_ok() {
                return;
            }
            if wake.enabled {
                let _ = start_wake(&app, &speech, wake.sensitivity);
            }
        });
}

fn on_talk(app: &AppHandle, speech: &Speech, event: &TalkEvent) {
    match event {
        TalkEvent::Listening => {
            speech.key_held.store(true, Ordering::SeqCst);
            // Juvo stops talking when the user starts to.
            if let Some(voice) = app.try_state::<crate::brain::Spoken>() {
                voice.hush();
            }
            cancel_wake(speech);
        }
        TalkEvent::Heard(_) | TalkEvent::Cancelled | TalkEvent::Failed(_) => {
            speech.key_held.store(false, Ordering::SeqCst);
        }
        _ => {}
    }
    let recognising = match event {
        TalkEvent::SoFar(_) if speech.remote.load(Ordering::SeqCst) => false,
        TalkEvent::SoFar(u) => with_speech(speech, |d| d.so_far(u.clone())),
        TalkEvent::Heard(u) => with_speech(speech, |d| d.finish(u.clone())),
        TalkEvent::Cancelled | TalkEvent::Failed(_) => with_speech(speech, Dictation::cancel),
        _ => false,
    };
    if *event == TalkEvent::Tapped {
        crate::bar::open_for_typing(app);
    }
    // While talking, the app the user is working in keeps the focus.
    if let Some(u) = update(event, recognising) {
        let _ = app.emit(EVENT, u);
    }
}

fn take_hotkey(hotkey: &Hotkey, talk: &PushToTalk) -> PlatformResult<OsHotkey> {
    let os = OsHotkey::new()?;
    os.set_hotkey(hotkey, talk.listener())?;
    Ok(os)
}

impl Listening {
    /// Call from Tauri's `setup`, which runs on the main thread.
    pub fn start(
        app: &AppHandle,
        hotkey: &Hotkey,
        languages: Vec<SpeechLanguage>,
        wake: WakeSettings,
    ) -> Self {
        let speech: Speech = Arc::default();
        load_speech(app, languages, wake, &speech);
        let hearing = speech.clone();
        let mut status = Status {
            hotkey: hotkey.to_string(),
            problem: None,
            talk_keys: TalkKeyNames::default(),
            live: false,
        };
        let handle = app.clone();
        let Ok(talk) = PushToTalk::start(
            Arc::new(OsMicrophone::new()),
            Arc::new(OsPermissions::new()),
            HoldTiming::default(),
            move |e| on_talk(&handle, &speech, &e),
        ) else {
            status.problem = Some(Problem::HotkeyFailed);
            return Self {
                status,
                hearing,
                talk: None,
                _hotkey: None,
            };
        };
        watch_keys(app, &hearing, talk.hold_only());
        let taken = take_hotkey(hotkey, &talk);
        status.problem = taken.as_ref().err().map(hotkey_problem);
        Self {
            status,
            hearing,
            talk: Some(talk),
            _hotkey: taken.ok(),
        }
    }
}

/// Whether Live is on.
#[tauri::command]
pub fn live_status(listening: State<'_, Listening>) -> bool {
    listening.hearing.live.load(Ordering::SeqCst)
}

/// Switches Live on or off, and keeps the choice for the next start.
#[tauri::command]
pub fn live_set(app: AppHandle, listening: State<'_, Listening>, on: bool) -> Result<bool, String> {
    let live = set_live(&app, &listening.hearing, on).map_err(str::to_owned)?;
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|_| "Live is on, but the settings folder was not found.")?;
    let mut settings = crate::accounts::load_settings(&app);
    settings.voice.live = live;
    juvo_core::settings::SettingsStore::new(dir)
        .save(&settings)
        .map_err(|_| "Live changed, but it could not be kept for the next start.")?;
    Ok(live)
}

#[tauri::command]
pub fn listening_status(listening: State<'_, Listening>) -> Status {
    Status {
        talk_keys: talk_key_names(listening.hearing.keys_watching.load(Ordering::SeqCst)),
        live: listening.hearing.live.load(Ordering::SeqCst),
        ..listening.status.clone()
    }
}

/// Esc in the window, or the Cancel button.
#[tauri::command]
pub fn cancel_listening(listening: State<'_, Listening>) {
    if let Some(talk) = &listening.talk {
        talk.cancel();
    }
    // A request the wake word started is dropped too.
    cancel_wake(&listening.hearing);
    with_speech(&listening.hearing, Dictation::cancel);
}

#[cfg(test)]
mod tests {
    use super::*;
    use juvo_core::ears::Utterance;
    use juvo_core::platform::Permission;

    #[test]
    fn the_ui_gets_a_length_never_the_audio() {
        let heard = TalkEvent::Heard(Utterance::new(vec![0.25; 24_000]));
        let json = serde_json::to_string(&update(&heard, true)).unwrap();
        assert_eq!(
            json,
            r#"{"state":"heard","seconds":1.5,"recognising":true}"#
        );
        let so_far = TalkEvent::SoFar(Utterance::new(vec![0.25; 24_000]));
        assert!(update(&so_far, true).is_none());
    }

    #[test]
    fn a_tap_is_not_a_listening_update() {
        assert!(update(&TalkEvent::Tapped, false).is_none());
    }

    #[test]
    fn problems_have_stable_codes() {
        let failed = |e| {
            serde_json::to_value(update(&TalkEvent::Failed(e), false)).unwrap()["problem"].clone()
        };
        assert_eq!(
            failed(PlatformError::PermissionDenied(Permission::Microphone)),
            "microphone_permission"
        );
        assert_eq!(
            failed(PlatformError::NotFound("microphone".into())),
            "no_microphone"
        );
        assert_eq!(failed(PlatformError::Timeout), "microphone_failed");
        assert_eq!(
            hotkey_problem(&PlatformError::HotkeyTaken),
            Problem::HotkeyTaken
        );
    }

    #[test]
    fn what_was_said_reaches_the_ui_in_stable_shapes() {
        use juvo_core::ears::{SttError, Transcript};
        let json = |e| serde_json::to_string(&said(e)).unwrap();
        assert_eq!(
            json(DictationEvent::Partial("open".into())),
            r#"{"state":"partial","text":"open"}"#
        );
        let t = Transcript {
            text: "Open Notes.".into(),
            language: Some(SpeechLanguage::English),
        };
        assert_eq!(
            json(DictationEvent::Final(t)),
            r#"{"state":"said","text":"Open Notes.","language":"english"}"#
        );
        assert_eq!(json(DictationEvent::NoSpeech), r#"{"state":"no_speech"}"#);
        assert_eq!(
            json(DictationEvent::Failed(SttError::NotInstalled)),
            r#"{"state":"failed","problem":"speech_failed"}"#
        );
    }

    #[test]
    fn no_speech_model_in_an_empty_folder() {
        let dir = std::env::temp_dir().join("juvo-no-models-here");
        assert!(speech_model(&dir).is_none());
    }

    #[test]
    fn the_wake_phrase_is_not_part_of_the_request() {
        use juvo_core::ears::Transcript;
        let json = |e| serde_json::to_string(&said(e)).unwrap();
        let t = |text: &str| Transcript {
            text: text.into(),
            language: None,
        };
        assert_eq!(
            json(DictationEvent::Final(t("Hey Juvo, open Notes."))),
            r#"{"state":"said","text":"open Notes.","language":null}"#
        );
        assert_eq!(
            json(DictationEvent::Partial("Juvo, scroll".into())),
            r#"{"state":"partial","text":"scroll"}"#
        );
        // Only the wake phrase: nothing was asked.
        assert_eq!(
            json(DictationEvent::Final(t("Hey Juvo."))),
            r#"{"state":"no_speech"}"#
        );
        assert_eq!(
            serde_json::to_string(&Update::WakeReady).unwrap(),
            r#"{"state":"wake_ready"}"#
        );
    }

    #[test]
    fn no_wake_model_in_an_empty_folder() {
        assert!(wake_model(&std::env::temp_dir().join("juvo-no-models-here")).is_none());
    }
}
