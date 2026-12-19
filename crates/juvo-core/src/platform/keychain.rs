//! `SecretStore` backed by the OS keychain: macOS Keychain and Windows
//! Credential Manager, through the `keyring` crate's native backends.

use super::{PlatformError, PlatformResult, Secret, SecretStore};

/// Keychain service name all Juvo secrets are stored under.
pub const SERVICE: &str = "app.juvo.desktop";

/// Real OS keychain. Never used in automated tests (see `docs/TESTING.md`).
#[derive(Debug, Clone)]
pub struct KeychainSecretStore {
    service: String,
}

impl Default for KeychainSecretStore {
    fn default() -> Self {
        Self::new(SERVICE)
    }
}

impl KeychainSecretStore {
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    fn entry(&self, key: &str) -> PlatformResult<keyring::Entry> {
        validate_key(key)?;
        keyring::Entry::new(&self.service, key).map_err(map_error)
    }
}

/// Secret names are short ASCII identifiers like `cloud.anthropic.api_key`.
pub fn validate_key(key: &str) -> PlatformResult<()> {
    let ok = !key.is_empty()
        && key.len() <= 128
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b));
    if ok {
        Ok(())
    } else {
        Err(PlatformError::NotFound("invalid secret name".into()))
    }
}

/// Maps keychain errors to platform errors without ever including secret
/// bytes (`keyring::Error::BadEncoding` carries them).
fn map_error(e: keyring::Error) -> PlatformError {
    use keyring::Error as K;
    match e {
        K::NoEntry => PlatformError::NotFound("secret".into()),
        K::NoStorageAccess(_) => PlatformError::Os("keychain is locked or not accessible".into()),
        K::PlatformFailure(_) => PlatformError::Os("keychain failure".into()),
        K::BadEncoding(_) => PlatformError::Os("stored secret is not valid UTF-8".into()),
        K::TooLong(field, _) => PlatformError::Os(format!("{field} is too long for the keychain")),
        K::Invalid(field, _) => PlatformError::Os(format!("invalid keychain {field}")),
        K::Ambiguous(_) => PlatformError::Os("more than one matching keychain entry".into()),
        _ => PlatformError::Os("keychain error".into()),
    }
}

impl SecretStore for KeychainSecretStore {
    fn get_secret(&self, key: &str) -> PlatformResult<Option<Secret>> {
        match self.entry(key)?.get_password() {
            Ok(v) => Ok(Some(Secret::new(v))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(map_error(e)),
        }
    }

    fn set_secret(&self, key: &str, value: &Secret) -> PlatformResult<()> {
        self.entry(key)?
            .set_password(value.expose())
            .map_err(map_error)
    }

    fn delete_secret(&self, key: &str) -> PlatformResult<()> {
        match self.entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(map_error(e)),
        }
    }

    /// Looks the item up by its attributes and never loads the secret, so
    /// macOS has nothing to ask the user about.
    #[cfg(target_os = "macos")]
    fn has_secret(&self, key: &str) -> PlatformResult<bool> {
        use security_framework::item::{ItemClass, ItemSearchOptions, Limit};
        /// `errSecItemNotFound`.
        const NOT_FOUND: i32 = -25300;
        validate_key(key)?;
        let found = ItemSearchOptions::new()
            .class(ItemClass::generic_password())
            .service(&self.service)
            .account(key)
            .load_attributes(true)
            .limit(Limit::Max(1))
            .search();
        match found {
            Ok(items) => Ok(!items.is_empty()),
            Err(e) if e.code() == NOT_FOUND => Ok(false),
            Err(_) => Err(PlatformError::Os("keychain error".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names() {
        assert!(validate_key("cloud.anthropic.api_key").is_ok());
        assert!(validate_key("a-b_c.1").is_ok());
        for bad in [
            "",
            "Has Upper",
            "space here",
            "slash/x",
            "ü",
            &"x".repeat(129),
        ] {
            assert!(validate_key(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn errors_never_carry_secret_bytes() {
        let e = map_error(keyring::Error::BadEncoding(b"sk-secret".to_vec()));
        assert!(!format!("{e} {e:?}").contains("sk-secret"));
        assert_eq!(
            map_error(keyring::Error::NoEntry),
            PlatformError::NotFound("secret".into())
        );
    }

    #[test]
    fn invalid_names_fail_before_touching_keychain() {
        let store = KeychainSecretStore::default();
        assert!(store.get_secret("Bad Name").is_err());
        assert!(store.set_secret("", &Secret::new("x")).is_err());
        assert!(store.delete_secret("a/b").is_err());
    }

    /// Touches the real OS keychain. Run manually:
    /// `cargo test -p juvo-core keychain_smoke -- --ignored`
    #[test]
    #[ignore = "uses the real OS keychain; run manually"]
    fn keychain_smoke() {
        let store = KeychainSecretStore::new("app.juvo.desktop.smoke-test");
        let key = "smoke.test_key";
        store.delete_secret(key).unwrap();
        assert_eq!(store.get_secret(key).unwrap(), None);
        assert!(!store.has_secret(key).unwrap());
        store.set_secret(key, &Secret::new("smoke-value")).unwrap();
        assert!(store.has_secret(key).unwrap());
        assert_eq!(
            store.get_secret(key).unwrap().unwrap().expose(),
            "smoke-value"
        );
        store
            .set_secret(key, &Secret::new("smoke-value-2"))
            .unwrap();
        assert_eq!(
            store.get_secret(key).unwrap().unwrap().expose(),
            "smoke-value-2"
        );
        store.delete_secret(key).unwrap();
        store.delete_secret(key).unwrap();
        assert_eq!(store.get_secret(key).unwrap(), None);
        assert!(!store.has_secret(key).unwrap());
    }
}
