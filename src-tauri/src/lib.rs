//! Tauri shell for Juvo. Keeps OS and model logic in `juvo-core`.

use juvo_core::AppInfo;

#[tauri::command]
fn app_info() -> AppInfo {
    juvo_core::app_info()
}

/// Starts the desktop app.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![app_info])
        .run(tauri::generate_context!())
        .expect("error while running Juvo");
}
