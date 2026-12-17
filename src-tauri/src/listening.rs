//! Push-to-talk in the app: takes the hotkey, opens the window on a tap and
//! tells the UI what Juvo hears. The UI turns the short codes into words.

use std::sync::Arc;

use juvo_core::ears::{HoldTiming, PushToTalk, TalkEvent};
use juvo_core::platform::{
    GlobalHotkey, OsHotkey, OsMicrophone, OsPermissions, PlatformError, PlatformResult,
};
use juvo_core::settings::Hotkey;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

const EVENT: &str = "listening";

/// Sent to the UI. Never holds audio or text.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Update {
    Listening,
    Level { level: f32 },
    Heard { seconds: f64 },
    Cancelled,
    Failed { problem: Problem },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    MicrophonePermission,
    NoMicrophone,
    MicrophoneFailed,
    HotkeyTaken,
    HotkeyFailed,
}

/// What the UI shows before anything was said.
#[derive(Debug, Clone, Serialize)]
pub struct Status {
    hotkey: String,
    problem: Option<Problem>,
}

/// Kept for the life of the app.
pub struct Listening {
    status: Status,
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

fn update(event: &TalkEvent) -> Option<Update> {
    Some(match event {
        TalkEvent::Tapped => return None,
        TalkEvent::Listening => Update::Listening,
        TalkEvent::Level(level) => Update::Level { level: *level },
        TalkEvent::Heard(u) => Update::Heard {
            seconds: u.duration().as_secs_f64(),
        },
        TalkEvent::Cancelled => Update::Cancelled,
        TalkEvent::Failed(e) => Update::Failed {
            problem: microphone_problem(e),
        },
    })
}

fn on_talk(app: &AppHandle, event: &TalkEvent) {
    if *event == TalkEvent::Tapped {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.show();
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
    }
    // While talking, the app the user is working in keeps the focus.
    if let Some(u) = update(event) {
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
    pub fn start(app: &AppHandle, hotkey: &Hotkey) -> Self {
        let mut status = Status {
            hotkey: hotkey.to_string(),
            problem: None,
        };
        let handle = app.clone();
        let Ok(talk) = PushToTalk::start(
            Arc::new(OsMicrophone::new()),
            Arc::new(OsPermissions::new()),
            HoldTiming::default(),
            move |e| on_talk(&handle, &e),
        ) else {
            status.problem = Some(Problem::HotkeyFailed);
            return Self {
                status,
                talk: None,
                _hotkey: None,
            };
        };
        let taken = take_hotkey(hotkey, &talk);
        status.problem = taken.as_ref().err().map(hotkey_problem);
        Self {
            status,
            talk: Some(talk),
            _hotkey: taken.ok(),
        }
    }
}

#[tauri::command]
pub fn listening_status(listening: State<'_, Listening>) -> Status {
    listening.status.clone()
}

/// Esc in the window, or the Cancel button.
#[tauri::command]
pub fn cancel_listening(listening: State<'_, Listening>) {
    if let Some(talk) = &listening.talk {
        talk.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use juvo_core::ears::Utterance;
    use juvo_core::platform::Permission;

    #[test]
    fn the_ui_gets_a_length_never_the_audio() {
        let heard = TalkEvent::Heard(Utterance::new(vec![0.25; 24_000]));
        let json = serde_json::to_string(&update(&heard)).unwrap();
        assert_eq!(json, r#"{"state":"heard","seconds":1.5}"#);
    }

    #[test]
    fn a_tap_is_not_a_listening_update() {
        assert_eq!(update(&TalkEvent::Tapped), None);
    }

    #[test]
    fn problems_have_stable_codes() {
        let failed =
            |e| serde_json::to_value(update(&TalkEvent::Failed(e))).unwrap()["problem"].clone();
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
}
