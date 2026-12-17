//! Tauri shell for Juvo. Keeps OS and model logic in `juvo-core`.

use juvo_core::AppInfo;

#[tauri::command]
fn app_info() -> AppInfo {
    juvo_core::app_info()
}

/// Starts the desktop app.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let fixture = std::env::args().any(|a| a == "--fixture");
    tauri::Builder::default()
        .setup(move |app| {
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
        .invoke_handler(tauri::generate_handler![app_info])
        .run(tauri::generate_context!())
        .expect("error while running Juvo");
}
