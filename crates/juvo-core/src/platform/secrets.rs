use super::PlatformResult;

/// A secret value (e.g. a cloud API key).
///
/// No `Display`, no `Serialize`, and `Debug` is redacted, so it cannot end up
/// in logs or config files by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Deliberately named so every read is easy to find in review.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

/// OS keychain: macOS Keychain, Windows Credential Manager.
/// Keys are plain names like `cloud.anthropic.api_key`.
pub trait SecretStore: Send + Sync {
    fn get_secret(&self, key: &str) -> PlatformResult<Option<Secret>>;
    fn set_secret(&self, key: &str, value: &Secret) -> PlatformResult<()>;
    /// Deleting a missing key is not an error.
    fn delete_secret(&self, key: &str) -> PlatformResult<()>;
    /// Whether a secret is stored, for showing "connected". Stores that can
    /// tell without reading the secret do so: on macOS, reading one makes
    /// the system ask the user, looking it up does not.
    fn has_secret(&self, key: &str) -> PlatformResult<bool> {
        Ok(self.get_secret(key)?.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_is_redacted() {
        let s = Secret::new("sk-very-secret");
        assert_eq!(format!("{s:?}"), "Secret(***)");
        assert_eq!(s.expose(), "sk-very-secret");
    }
}
