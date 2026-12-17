//! Loading and saving the settings file.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use super::migrate::{migrate, MigrateError};
use super::model::{Settings, CURRENT_VERSION};
use super::validate::Issue;

pub const FILE_NAME: &str = "settings.json";

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("could not access settings file: {0}")]
    Io(#[from] io::Error),
    #[error("settings were written by a newer Juvo (version {found}); not changing them")]
    NewerVersion { found: u32 },
    #[error("invalid settings: {}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    Invalid(Vec<Issue>),
}

/// Something worth telling the user after loading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadNote {
    /// No file yet; defaults are in use.
    UsingDefaults,
    /// The file was upgraded from an older version.
    Migrated { from: u32 },
    /// The file could not be read as settings and was moved aside.
    CorruptBackedUp(PathBuf),
    /// These values were invalid and reset to defaults.
    Repaired(Vec<Issue>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub settings: Settings,
    pub notes: Vec<LoadNote>,
}

/// Reads and writes `settings.json` in one folder (the app config folder).
#[derive(Debug, Clone)]
pub struct SettingsStore {
    dir: PathBuf,
}

impl SettingsStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn path(&self) -> PathBuf {
        self.dir.join(FILE_NAME)
    }

    /// Loads settings, upgrading and repairing as needed. Only fails on I/O
    /// errors or a file from a newer Juvo; anything else falls back to
    /// defaults with a note.
    pub fn load(&self) -> Result<Loaded, SettingsError> {
        let path = self.path();
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Loaded {
                    settings: Settings::default(),
                    notes: vec![LoadNote::UsingDefaults],
                })
            }
            Err(e) if e.kind() == io::ErrorKind::InvalidData => return self.back_up_corrupt(),
            Err(e) => return Err(e.into()),
        };
        let Ok(mut value) = serde_json::from_str::<Value>(&text) else {
            return self.back_up_corrupt();
        };
        let from = match migrate(&mut value) {
            Ok(v) => v,
            Err(MigrateError::NewerVersion { found }) => {
                return Err(SettingsError::NewerVersion { found })
            }
            Err(MigrateError::NotAnObject) => return self.back_up_corrupt(),
        };
        let Ok(mut settings) = serde_json::from_value::<Settings>(value) else {
            return self.back_up_corrupt();
        };
        let mut notes = Vec::new();
        if from != CURRENT_VERSION {
            notes.push(LoadNote::Migrated { from });
        }
        let repaired = settings.repair();
        if !repaired.is_empty() {
            notes.push(LoadNote::Repaired(repaired));
        }
        Ok(Loaded { settings, notes })
    }

    /// Validates and writes settings atomically (temp file + rename).
    /// Refuses to overwrite a file written by a newer Juvo.
    pub fn save(&self, settings: &Settings) -> Result<(), SettingsError> {
        let issues = settings.validate();
        if !issues.is_empty() {
            return Err(SettingsError::Invalid(issues));
        }
        if let Some(found) = self.on_disk_version()? {
            if found > CURRENT_VERSION {
                return Err(SettingsError::NewerVersion { found });
            }
        }
        fs::create_dir_all(&self.dir)?;
        let mut to_write = settings.clone();
        to_write.version = CURRENT_VERSION;
        let json = serde_json::to_string_pretty(&to_write).map_err(io::Error::other)?;
        let tmp = self.dir.join(format!("{FILE_NAME}.tmp"));
        {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(json.as_bytes())?;
            f.write_all(b"\n")?;
            f.sync_all()?;
        }
        replace(&tmp, &self.path())?;
        Ok(())
    }

    fn on_disk_version(&self) -> Result<Option<u32>, SettingsError> {
        match fs::read_to_string(self.path()) {
            Ok(t) => Ok(serde_json::from_str::<Value>(&t)
                .ok()
                .and_then(|v| v.get("version").and_then(Value::as_u64))
                .map(|v| u32::try_from(v).unwrap_or(u32::MAX))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) if e.kind() == io::ErrorKind::InvalidData => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn back_up_corrupt(&self) -> Result<Loaded, SettingsError> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let backup = self.dir.join(format!("settings.corrupt-{stamp}.json"));
        fs::rename(self.path(), &backup)?;
        Ok(Loaded {
            settings: Settings::default(),
            notes: vec![LoadNote::CorruptBackedUp(backup)],
        })
    }
}

fn replace(from: &Path, to: &Path) -> io::Result<()> {
    // `rename` replaces an existing file atomically on both macOS and Windows (MoveFileEx).
    fs::rename(from, to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mode::Mode;

    fn store() -> (tempfile::TempDir, SettingsStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(dir.path().join("juvo"));
        (dir, store)
    }

    fn write(store: &SettingsStore, text: &str) {
        fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        fs::write(store.path(), text).unwrap();
    }

    #[test]
    fn missing_file_gives_defaults() {
        let (_d, s) = store();
        let l = s.load().unwrap();
        assert_eq!(l.settings, Settings::default());
        assert_eq!(l.notes, vec![LoadNote::UsingDefaults]);
    }

    #[test]
    fn save_then_load_roundtrips() {
        let (_d, s) = store();
        let mut settings = Settings::default();
        settings.general.hotkey = "Ctrl+Shift+J".into();
        settings.modes.default_mode = Mode::Teach;
        s.save(&settings).unwrap();
        let l = s.load().unwrap();
        assert_eq!(l.settings, settings);
        assert!(l.notes.is_empty());
        assert!(!s.path().with_file_name("settings.json.tmp").exists());
    }

    #[test]
    fn save_rejects_invalid() {
        let (_d, s) = store();
        let mut settings = Settings::default();
        settings.safety.max_steps = 0;
        assert!(matches!(s.save(&settings), Err(SettingsError::Invalid(i)) if i.len() == 1));
        assert!(!s.path().exists());
    }

    #[test]
    fn partial_file_fills_defaults() {
        let (_d, s) = store();
        write(
            &s,
            r#"{"version":1,"general":{"hotkey":"Alt+J"},"unknown_future_field":3}"#,
        );
        let l = s.load().unwrap();
        assert_eq!(l.settings.general.hotkey, "Alt+J");
        assert!(l.settings.general.wake_word_enabled);
        assert_eq!(l.settings.safety, Settings::default().safety);
    }

    #[test]
    fn unversioned_file_is_migrated() {
        let (_d, s) = store();
        write(&s, r#"{"general":{"hotkey":"Alt+J"}}"#);
        let l = s.load().unwrap();
        assert_eq!(l.notes, vec![LoadNote::Migrated { from: 0 }]);
        assert_eq!(l.settings.version, CURRENT_VERSION);
    }

    #[test]
    fn corrupt_file_is_backed_up() {
        let (_d, s) = store();
        for bad in [
            "{not json",
            "[1,2,3]",
            r#"{"general":{"wake_word_enabled":"yes"}}"#,
        ] {
            write(&s, bad);
            let l = s.load().unwrap();
            assert_eq!(l.settings, Settings::default());
            let [LoadNote::CorruptBackedUp(backup)] = l.notes.as_slice() else {
                panic!("expected backup note for {bad}, got {:?}", l.notes)
            };
            assert_eq!(fs::read_to_string(backup).unwrap(), bad);
            assert!(!s.path().exists());
            fs::remove_file(backup).unwrap();
        }
    }

    #[test]
    fn invalid_values_are_repaired_on_load() {
        let (_d, s) = store();
        write(
            &s,
            r#"{"version":1,"general":{"hotkey":"Space"},"safety":{"max_steps":0}}"#,
        );
        let l = s.load().unwrap();
        assert_eq!(l.settings.general.hotkey, "Ctrl+Space");
        assert_eq!(l.settings.safety.max_steps, 40);
        assert!(matches!(&l.notes[..], [LoadNote::Repaired(i)] if i.len() == 2));
    }

    #[test]
    fn newer_file_is_never_overwritten() {
        let (_d, s) = store();
        let newer = format!(r#"{{"version":{}}}"#, CURRENT_VERSION + 1);
        write(&s, &newer);
        assert!(matches!(s.load(), Err(SettingsError::NewerVersion { .. })));
        assert!(matches!(
            s.save(&Settings::default()),
            Err(SettingsError::NewerVersion { .. })
        ));
        assert_eq!(fs::read_to_string(s.path()).unwrap(), newer);
    }

    #[test]
    fn saved_file_has_no_secret_fields() {
        let (_d, s) = store();
        s.save(&Settings::default()).unwrap();
        let text = fs::read_to_string(s.path()).unwrap().to_lowercase();
        assert!(!text.contains("api_key") && !text.contains("password") && !text.contains("token"));
    }
}
