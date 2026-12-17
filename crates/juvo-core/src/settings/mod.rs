//! Versioned settings file. Secrets never go here: they live in the OS
//! keychain through `platform::SecretStore` (see [`secrets`]).

mod hotkey;
mod migrate;
mod model;
pub mod secrets;
mod store;
mod validate;

pub use hotkey::{Hotkey, HotkeyError, Modifier};
pub use migrate::{migrate, MigrateError};
pub use model::*;
pub use store::{LoadNote, Loaded, SettingsError, SettingsStore, FILE_NAME};
pub use validate::{Issue, UI_LOCALES};
