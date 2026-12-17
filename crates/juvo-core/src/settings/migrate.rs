//! Upgrading settings files written by older Juvo versions.
//!
//! Each step turns version `n` JSON into version `n + 1` JSON. Steps work on
//! raw `serde_json::Value` so old shapes never need old Rust types.

use serde_json::Value;

use super::model::CURRENT_VERSION;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MigrateError {
    #[error("settings were written by a newer Juvo (version {found})")]
    NewerVersion { found: u32 },
    #[error("settings file is not a JSON object")]
    NotAnObject,
}

type Step = fn(&mut serde_json::Map<String, Value>);

/// `STEPS[n]` upgrades version `n` to `n + 1`.
const STEPS: [Step; CURRENT_VERSION as usize] = [v0_to_v1];

/// Version 0: files from pre-release builds that had no `version` field.
/// The layout matches version 1, so only the marker is added.
fn v0_to_v1(_obj: &mut serde_json::Map<String, Value>) {}

/// Migrates `value` in place. Returns the version it started at.
pub fn migrate(value: &mut Value) -> Result<u32, MigrateError> {
    let obj = value.as_object_mut().ok_or(MigrateError::NotAnObject)?;
    let found = obj
        .get("version")
        .and_then(Value::as_u64)
        .map(|v| u32::try_from(v).unwrap_or(u32::MAX))
        .unwrap_or(0);
    if found > CURRENT_VERSION {
        return Err(MigrateError::NewerVersion { found });
    }
    for step in &STEPS[found as usize..] {
        step(obj);
    }
    obj.insert("version".into(), Value::from(CURRENT_VERSION));
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn current_is_untouched() {
        let mut v = json!({"version": CURRENT_VERSION, "general": {"hotkey": "Ctrl+J"}});
        let before = v.clone();
        assert_eq!(migrate(&mut v).unwrap(), CURRENT_VERSION);
        assert_eq!(v, before);
    }

    #[test]
    fn unversioned_becomes_current() {
        let mut v = json!({"general": {"hotkey": "Ctrl+J"}});
        assert_eq!(migrate(&mut v).unwrap(), 0);
        assert_eq!(v["version"], json!(CURRENT_VERSION));
        assert_eq!(v["general"]["hotkey"], json!("Ctrl+J"));
    }

    #[test]
    fn newer_is_refused() {
        let mut v = json!({"version": CURRENT_VERSION + 1});
        assert_eq!(
            migrate(&mut v),
            Err(MigrateError::NewerVersion {
                found: CURRENT_VERSION + 1
            })
        );
        let mut huge = json!({"version": u64::MAX});
        assert!(matches!(
            migrate(&mut huge),
            Err(MigrateError::NewerVersion { .. })
        ));
    }

    #[test]
    fn non_object_is_refused() {
        assert_eq!(migrate(&mut json!([1, 2])), Err(MigrateError::NotAnObject));
    }
}
