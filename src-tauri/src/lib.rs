//! Tauri shell for Juvo. Keeps OS and model logic in `juvo-core`.

mod accounts;
mod activity;
mod bar;
mod brain;
mod listening;
mod notes;
mod overlay;
mod panel;
mod preferences;
mod privacy;
mod setup;
mod skills;
mod tray;
mod updates;

use juvo_core::settings::{Hotkey, Settings, SettingsStore};
use juvo_core::AppInfo;
use tauri::Manager;

use brain::Brain;
use listening::Listening;

#[tauri::command]
fn app_info() -> AppInfo {
    juvo_core::app_info()
}

/// The user's settings, or the defaults when there are none to read.
fn load_settings(app: &tauri::App) -> Settings {
    app.path()
        .app_config_dir()
        .ok()
        .and_then(|dir| SettingsStore::new(dir).load().ok())
        .map(|loaded| loaded.settings)
        .unwrap_or_default()
}

/// Starts the desktop app.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let fixture = std::env::args().any(|a| a == "--fixture");
    tauri::Builder::default()
        .setup(move |app| {
            let settings = load_settings(app);
            // Loading repairs a bad hotkey, so this only fails on a bug.
            let hotkey = Hotkey::parse(&settings.general.hotkey)?;
            activity::prune(app.handle(), settings.privacy.audit_retention_days);
            app.manage(setup::Setup::default());
            app.manage(panel::Panel::default());
            // Juvo works without the overlay; it only loses its drawings.
            let _ = overlay::open(app.handle());
            overlay::follow_pointer(app.handle(), settings.ui.spark_follows_pointer);
            // Without its own window the bar is still in the main window.
            let _ = bar::open(app.handle(), settings.ui.bar_position);
            app.manage(accounts::Accounts::default());
            app.manage(notes::Tracker::default());
            app.manage(brain::Spoken::new(settings.voice.tts_enabled));
            app.manage(Brain::start(app.handle(), &settings));
            notes::refresh(app.handle());
            skills::refresh(app.handle());
            let languages = settings.general.speech_languages.clone();
            let wake = listening::WakeSettings {
                enabled: settings.general.wake_word_enabled,
                sensitivity: settings.general.wake_sensitivity,
                live: settings.voice.live,
            };
            app.manage(Listening::start(app.handle(), &hotkey, languages, wake));
            // Without the panel a click on the icon opens the main window.
            let _ = panel::open(app.handle());
            // Without the icon Juvo still works from its window and the talk key.
            let _ = tray::install(app.handle());
            // After Setup Juvo lives in the menu bar: no window, no Dock icon.
            panel::install_main(app.handle());
            updates::start(app.handle(), settings.general.update_check_daily);
            if fixture {
                // Test fixture window for end-to-end checks (`--fixture`).
                tauri::WebviewWindowBuilder::new(
                    app,
                    "fixture",
                    tauri::WebviewUrl::App("fixture.html".into()),
                )
                .title("Juvo Fixture")
                .inner_size(480.0, 560.0)
                .build()?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            listening::listening_status,
            listening::live_status,
            listening::live_set,
            listening::cancel_listening,
            activity::activity_list,
            activity::activity_export,
            activity::activity_delete_all,
            accounts::accounts_status,
            accounts::accounts_find,
            accounts::accounts_sign_in,
            accounts::accounts_get_codex,
            accounts::accounts_sign_out,
            accounts::accounts_set_key,
            accounts::accounts_models,
            accounts::accounts_use,
            accounts::accounts_set_screenshots,
            accounts::accounts_voice,
            bar::bar_show,
            bar::bar_hide,
            bar::bar_resize,
            bar::bar_remember,
            bar::bar_open_main,
            panel::main_ready,
            panel::setup_done,
            panel::panel_hide,
            panel::panel_resize,
            panel::panel_open_main,
            panel::panel_quit,
            privacy::sharing_status,
            privacy::sharing_set,
            setup::setup_status,
            setup::setup_download,
            setup::setup_cancel,
            setup::setup_request_permission,
            setup::setup_open_settings,
            setup::setup_restart,
            preferences::settings_get,
            preferences::settings_set,
            updates::update_status,
            updates::update_check,
            updates::update_set_daily,
            updates::update_open,
            skills::skills_list,
            skills::skill_save,
            skills::skill_rename,
            skills::skill_set_phrases,
            skills::skill_delete,
            skills::skill_run,
            skills::skill_export,
            skills::skill_import_preview,
            skills::skill_import_save,
            notes::recent_list,
            notes::recent_set,
            notes::recent_clear,
            notes::notes_list,
            notes::notes_add,
            notes::notes_remove,
            notes::notes_clear,
            brain::spoken_set,
            brain::spoken_sample,
            brain::ask,
            brain::answer_confirm,
            brain::resume_task,
            brain::stop_task,
            brain::set_mode,
            brain::current_mode
        ])
        .build(tauri::generate_context!())
        .expect("error while running Juvo")
        .run(|app, event| {
            // A click on the Dock icon, or opening Juvo again, brings the
            // main window back.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                panel::show_main(app, None);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
        });
}
