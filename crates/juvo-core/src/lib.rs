//! Juvo core library. See `docs/SPEC.md` for the product spec.

pub mod action;
pub mod audit;
pub mod brain;
pub mod ears;
pub mod eyes;
pub mod guard;
pub mod hands;
pub mod hardware;
pub mod memory;
pub mod mode;
pub mod models;
pub mod platform;
pub mod providers;
pub mod settings;
pub mod skills;
pub mod stop;
pub mod voice;
pub mod wake;

#[cfg(test)]
mod e2e_tests;

use serde::Serialize;

/// Basic information about the running build, shown in the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppInfo {
    pub name: &'static str,
    pub version: &'static str,
}

/// Returns the app name and the core crate version.
pub fn app_info() -> AppInfo {
    AppInfo {
        name: "Juvo",
        version: env!("CARGO_PKG_VERSION"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_info_has_name_and_version() {
        let info = app_info();
        assert_eq!(info.name, "Juvo");
        assert!(!info.version.is_empty());
    }

    #[test]
    fn app_info_serializes_as_camel_free_json() {
        let json = serde_json::to_string(&app_info()).unwrap();
        assert!(json.contains("\"name\":\"Juvo\""));
        assert!(json.contains("\"version\""));
    }
}
