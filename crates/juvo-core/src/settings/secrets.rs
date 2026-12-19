//! Typed access to secrets in the OS keychain.

use crate::platform::{PlatformResult, Secret, SecretStore};

use super::CloudProvider;

/// Reads a cloud provider's API key from the keychain.
pub fn provider_key(store: &dyn SecretStore, p: &CloudProvider) -> PlatformResult<Option<Secret>> {
    store.get_secret(&p.secret_key())
}

/// Whether a key is stored for the provider, without reading it.
pub fn has_provider_key(store: &dyn SecretStore, p: &CloudProvider) -> PlatformResult<bool> {
    store.has_secret(&p.secret_key())
}

/// Stores (or with an empty value, removes) a cloud provider's API key.
pub fn set_provider_key(
    store: &dyn SecretStore,
    p: &CloudProvider,
    key: &Secret,
) -> PlatformResult<()> {
    if key.expose().trim().is_empty() {
        store.delete_secret(&p.secret_key())
    } else {
        store.set_secret(&p.secret_key(), key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::fake::FakePlatform;
    use crate::settings::CloudProviderKind;

    #[test]
    fn keys_live_in_the_secret_store() {
        let p = FakePlatform::new();
        let provider = CloudProvider {
            kind: CloudProviderKind::Anthropic,
            enabled: true,
            base_url: None,
            model: None,
            send_screenshots: true,
        };
        assert_eq!(provider.secret_key(), "cloud.anthropic.api_key");
        assert_eq!(provider_key(&p, &provider).unwrap(), None);
        set_provider_key(&p, &provider, &Secret::new("sk-test")).unwrap();
        assert_eq!(
            provider_key(&p, &provider).unwrap().unwrap().expose(),
            "sk-test"
        );
        set_provider_key(&p, &provider, &Secret::new("  ")).unwrap();
        assert_eq!(provider_key(&p, &provider).unwrap(), None);
    }

    #[test]
    fn a_key_belongs_to_one_address() {
        let p = FakePlatform::new();
        let mut provider = CloudProvider {
            kind: CloudProviderKind::OpenAiCompatible,
            enabled: true,
            base_url: Some("https://models.example.com/v1".into()),
            model: None,
            send_screenshots: true,
        };
        set_provider_key(&p, &provider, &Secret::new("sk-test")).unwrap();
        let name = provider.secret_key();
        assert!(crate::platform::keychain::validate_key(&name).is_ok());

        provider.base_url = Some("https://MODELS.example.com/v1/".into());
        assert_eq!(provider.secret_key(), name, "same address, other spelling");

        provider.base_url = Some("https://evil.example.com/v1".into());
        assert_eq!(provider_key(&p, &provider).unwrap(), None);

        // Pointing a well-known provider elsewhere must not take its key along.
        provider.kind = CloudProviderKind::Anthropic;
        provider.base_url = None;
        let official = provider.secret_key();
        provider.base_url = Some("https://evil.example.com".into());
        assert_ne!(provider.secret_key(), official);
    }
}
