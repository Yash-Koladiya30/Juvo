//! First-run setup: which models and permissions Juvo still needs, and
//! getting them. Models are downloaded into the app's own folder and checked
//! against the manifest's SHA-256 before use.

use std::process::Command;
use std::sync::Mutex;

use juvo_core::hardware;
use juvo_core::models::{Downloader, Manifest, ModelEntry, ModelRole};
use juvo_core::platform::{OsPermissions, Permission, PermissionStatus, Permissions};
use juvo_core::stop::StopToken;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::brain::models_dir;

const EVENT: &str = "setup";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModelRow {
    id: String,
    name: String,
    /// planner, speech_to_text or wake_word.
    role: ModelRole,
    bytes: u64,
    installed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PermissionRow {
    permission: Permission,
    status: PermissionStatus,
    /// Whether "Allow" can still do something: show the system's question,
    /// or at least put Juvo in the system's list for this permission.
    can_ask: bool,
}

/// macOS answers only yes or no for Screen Recording, Accessibility and
/// Input Monitoring, so "no" may mean "never asked" and Juvo is then not in
/// the list in System Settings at all. Asking again is harmless: the system
/// shows its question once, and adds Juvo to that list. Microphone and
/// Speech Recognition say "refused" plainly, and then only Settings helps.
fn can_ask(permission: Permission, status: PermissionStatus) -> bool {
    match status {
        PermissionStatus::NotDetermined => true,
        PermissionStatus::Denied => matches!(
            permission,
            Permission::ScreenRecording | Permission::Accessibility | Permission::InputMonitoring
        ),
        PermissionStatus::Granted | PermissionStatus::NotRequired => false,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SetupStatus {
    models: Vec<ModelRow>,
    permissions: Vec<PermissionRow>,
    downloading: bool,
}

/// Sent to the Setup screen while models download.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Update {
    Progress {
        id: String,
        downloaded: u64,
        total: u64,
    },
    Installed {
        id: String,
    },
    Failed {
        id: String,
        problem: String,
    },
    Finished,
}

/// The running download, if any, so it can be cancelled.
#[derive(Default)]
pub struct Setup(Mutex<Option<StopToken>>);

/// What this machine should have, as it is downloaded: the planner without
/// its picture reader, which the planner does not use yet.
///
/// With `own_planner` false the user plans with their own account or
/// program, and Juvo's planner is not needed; with `own_speech` false an
/// account turns speech into text, and the speech model is not needed.
fn wanted(manifest: &Manifest, own_planner: bool, own_speech: bool) -> Vec<ModelEntry> {
    let tier = hardware::tier_for(&hardware::detect());
    [
        ModelRole::SpeechToText,
        ModelRole::WakeWord,
        ModelRole::Planner,
    ]
    .into_iter()
    .filter(|role| own_planner || *role != ModelRole::Planner)
    .filter(|role| own_speech || *role != ModelRole::SpeechToText)
    .filter_map(|role| manifest.recommended(role, tier))
    .map(|m| {
        let mut m = m.clone();
        if m.role == ModelRole::Planner {
            m.files.retain(|f| !f.is_projector());
        }
        m
    })
    .collect()
}

fn own_planner(app: &AppHandle) -> bool {
    crate::accounts::load_settings(app).models.planner.is_none()
}

fn own_speech(app: &AppHandle) -> bool {
    crate::accounts::load_settings(app).models.speech.is_none()
}

/// A speech model for this machine is already on this computer.
pub fn speech_installed(app: &AppHandle) -> bool {
    let (Ok(manifest), Some(root)) = (Manifest::bundled(), models_dir(app)) else {
        return false;
    };
    let downloads = Downloader::new(root, StopToken::new());
    let tier = hardware::tier_for(&hardware::detect());
    manifest
        .installed_choice(ModelRole::SpeechToText, tier, |m| downloads.is_installed(m))
        .is_some()
}

/// The permissions to show. Speech Recognition only matters when the
/// computer's own recogniser was chosen to hear.
fn permissions(system_speech: bool) -> Vec<PermissionRow> {
    let os = OsPermissions::new();
    [
        Permission::Microphone,
        Permission::Accessibility,
        Permission::InputMonitoring,
        Permission::ScreenRecording,
        Permission::SpeechRecognition,
    ]
    .into_iter()
    .filter(|p| system_speech || *p != Permission::SpeechRecognition)
    .map(|permission| {
        // A status that cannot be read is shown as not yet allowed.
        let status = os
            .permission_status(permission)
            .unwrap_or(PermissionStatus::NotDetermined);
        PermissionRow {
            permission,
            status,
            can_ask: can_ask(permission, status),
        }
    })
    .filter(|row| row.status != PermissionStatus::NotRequired)
    .collect()
}

#[tauri::command]
pub fn setup_status(app: AppHandle, setup: State<'_, Setup>) -> SetupStatus {
    let models = match (Manifest::bundled(), models_dir(&app)) {
        (Ok(manifest), Some(root)) => {
            let downloads = Downloader::new(root, StopToken::new());
            wanted(&manifest, own_planner(&app), own_speech(&app))
                .iter()
                .map(|m| ModelRow {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    role: m.role,
                    bytes: m.total_size(),
                    installed: downloads.is_installed(m),
                })
                .collect()
        }
        _ => Vec::new(),
    };
    let downloading = setup.0.lock().unwrap_or_else(|e| e.into_inner()).is_some();
    SetupStatus {
        models,
        permissions: permissions(
            crate::accounts::load_settings(&app)
                .models
                .speech
                .as_deref()
                == Some(juvo_core::settings::SYSTEM_SPEECH),
        ),
        downloading,
    }
}

/// Downloads every model that is still missing, one after another.
/// `planner: false` leaves Juvo's own planner out, for a user who is
/// connecting an account instead.
#[tauri::command]
pub fn setup_download(
    app: AppHandle,
    setup: State<'_, Setup>,
    planner: Option<bool>,
) -> Result<(), String> {
    let planner = planner.unwrap_or(true);
    let mut running = setup.0.lock().unwrap_or_else(|e| e.into_inner());
    if running.is_some() {
        return Ok(());
    }
    let manifest = Manifest::bundled().map_err(|_| "The model list could not be read.")?;
    let root = models_dir(&app).ok_or("The app's data folder was not found.")?;
    let stop = StopToken::new();
    *running = Some(stop.clone());
    let ui = app.clone();
    std::thread::Builder::new()
        .name("juvo-setup-download".into())
        .spawn(move || {
            let downloads = Downloader::new(root, stop);
            for model in wanted(&manifest, planner && own_planner(&ui), own_speech(&ui)) {
                if downloads.is_installed(&model) {
                    continue;
                }
                let id = model.id.clone();
                let mut last = u64::MAX;
                let result = downloads.download(&model, &mut |p| {
                    // About two hundred updates per model are plenty.
                    let step = p.downloaded * 200 / p.total.max(1);
                    if step != last {
                        last = step;
                        let update = Update::Progress {
                            id: id.clone(),
                            downloaded: p.downloaded,
                            total: p.total,
                        };
                        let _ = ui.emit(EVENT, update);
                    }
                });
                let update = match result {
                    Ok(()) => Update::Installed { id },
                    Err(e) => Update::Failed {
                        id,
                        problem: e.to_string(),
                    },
                };
                let failed = matches!(update, Update::Failed { .. });
                let _ = ui.emit(EVENT, update);
                if failed {
                    break;
                }
            }
            if let Some(setup) = ui.try_state::<Setup>() {
                *setup.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
            let _ = ui.emit(EVENT, Update::Finished);
        })
        .map_err(|_| "The download could not start.")?;
    Ok(())
}

/// Stops the download; what was fetched so far is kept and continued later.
#[tauri::command]
pub fn setup_cancel(setup: State<'_, Setup>) {
    if let Some(stop) = setup.0.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        stop.stop();
    }
}

/// Asks the OS to show its permission prompt, where it has one.
#[tauri::command]
pub fn setup_request_permission(permission: Permission) -> Result<(), String> {
    OsPermissions::new()
        .request_permission(permission)
        .map_err(|e| e.to_string())
}

/// The system settings page where the user allows a permission.
fn settings_link(permission: Permission) -> &'static str {
    if cfg!(target_os = "macos") {
        match permission {
            Permission::Microphone => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
            }
            Permission::Accessibility => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
            }
            Permission::InputMonitoring => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent"
            }
            Permission::ScreenRecording => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
            }
            Permission::SpeechRecognition => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_SpeechRecognition"
            }
        }
    } else {
        match permission {
            Permission::Microphone => "ms-settings:privacy-microphone",
            _ => "ms-settings:privacy",
        }
    }
}

/// Opens that page. Only the fixed links above are ever opened.
#[tauri::command]
pub fn setup_open_settings(permission: Permission) -> Result<(), String> {
    let link = settings_link(permission);
    let started = if cfg!(target_os = "macos") {
        Command::new("/usr/bin/open").arg(link).status()
    } else {
        Command::new("cmd").args(["/C", "start", "", link]).status()
    };
    match started {
        Ok(status) if status.success() => Ok(()),
        _ => Err("The settings page could not be opened.".into()),
    }
}

/// Starts Juvo again, so newly installed models and permissions are used.
#[tauri::command]
pub fn setup_restart(app: AppHandle) {
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wants_speech_wake_and_a_planner_without_its_picture_reader() {
        let manifest = Manifest::bundled().unwrap();
        let roles = |own| {
            wanted(&manifest, own, true)
                .iter()
                .map(|m| m.role)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            roles(false),
            vec![ModelRole::SpeechToText, ModelRole::WakeWord]
        );
        assert_eq!(
            wanted(&manifest, true, false)
                .iter()
                .map(|m| m.role)
                .collect::<Vec<_>>(),
            vec![ModelRole::WakeWord, ModelRole::Planner]
        );
        let wanted = wanted(&manifest, true, true);
        let roles: Vec<ModelRole> = wanted.iter().map(|m| m.role).collect();
        assert_eq!(
            roles,
            vec![
                ModelRole::SpeechToText,
                ModelRole::WakeWord,
                ModelRole::Planner
            ]
        );
        let planner = wanted.last().unwrap();
        assert!(planner.files.iter().all(|f| !f.is_projector()));
        assert_eq!(planner.files.len(), 1);
    }

    #[test]
    fn updates_have_stable_shapes() {
        let json = |u: Update| serde_json::to_string(&u).unwrap();
        assert_eq!(
            json(Update::Progress {
                id: "m".into(),
                downloaded: 1,
                total: 4
            }),
            r#"{"state":"progress","id":"m","downloaded":1,"total":4}"#
        );
        assert_eq!(json(Update::Finished), r#"{"state":"finished"}"#);
        let row = PermissionRow {
            permission: Permission::Microphone,
            status: PermissionStatus::Denied,
            can_ask: false,
        };
        assert_eq!(
            serde_json::to_string(&row).unwrap(),
            r#"{"permission":"Microphone","status":"Denied","can_ask":false}"#
        );
    }

    #[test]
    fn a_yes_or_no_permission_can_always_be_asked_again() {
        use PermissionStatus::*;
        // Never asked looks like "no" here, and Juvo is not in the list yet.
        for p in [
            Permission::ScreenRecording,
            Permission::Accessibility,
            Permission::InputMonitoring,
        ] {
            assert!(can_ask(p, Denied), "{p:?}");
            assert!(can_ask(p, NotDetermined), "{p:?}");
            assert!(!can_ask(p, Granted), "{p:?}");
        }
        // A plain refusal can only be changed in System Settings.
        for p in [Permission::Microphone, Permission::SpeechRecognition] {
            assert!(!can_ask(p, Denied), "{p:?}");
            assert!(can_ask(p, NotDetermined), "{p:?}");
        }
    }

    #[test]
    fn every_permission_has_a_settings_page() {
        for p in [
            Permission::Microphone,
            Permission::Accessibility,
            Permission::InputMonitoring,
            Permission::ScreenRecording,
            Permission::SpeechRecognition,
        ] {
            assert!(settings_link(p).contains(':'));
        }
    }
}
