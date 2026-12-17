//! OS-keychain-backed secret store and the database master key lifecycle.
//!
//! Fails closed: if the keychain is unavailable there is no plaintext
//! fallback. A missing or corrupt key is never regenerated over existing data.

use std::sync::OnceLock;

use crate::error::{HubError, HubResult};
use crate::security::Secret;
use crate::security::secret_store::{SecretStore, names};

/// Length of the database master key in bytes (256-bit).
pub const MASTER_KEY_LEN: usize = 32;

/// Service name used for every Hierarchy keychain entry.
pub const SERVICE_NAME: &str = "com.hierarchy.app";

/// Secret store backed by the platform credential store via `keyring-core`:
/// Windows Credential Manager, macOS Keychain, or Secret Service on Linux.
#[derive(Debug, Clone)]
pub struct KeychainStore {
    service: String,
}

impl KeychainStore {
    /// Create a store for `service`, initializing the platform backend once.
    pub fn new(service: impl Into<String>) -> HubResult<Self> {
        ensure_platform_store()?;
        Ok(Self {
            service: service.into(),
        })
    }

    fn entry(&self, name: &str) -> HubResult<keyring_core::Entry> {
        keyring_core::Entry::new(&self.service, name)
            .map_err(|err| map_store_error("create entry", name, err))
    }
}

impl SecretStore for KeychainStore {
    fn get(&self, name: &str) -> HubResult<Option<Secret<Vec<u8>>>> {
        let entry = self.entry(name)?;
        match entry.get_secret() {
            Ok(value) => Ok(Some(Secret::new(value))),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(err) => Err(map_store_error("read", name, err)),
        }
    }

    fn set(&self, name: &str, value: Secret<Vec<u8>>) -> HubResult<()> {
        let entry = self.entry(name)?;
        entry
            .set_secret(value.expose_secret())
            .map_err(|err| map_store_error("write", name, err))
    }

    fn delete(&self, name: &str) -> HubResult<()> {
        let entry = self.entry(name)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(err) => Err(map_store_error("delete", name, err)),
        }
    }
}

/// Initialize the platform credential store exactly once per process.
fn ensure_platform_store() -> HubResult<()> {
    static INIT: OnceLock<Result<(), String>> = OnceLock::new();
    match INIT.get_or_init(|| {
        let store = platform_store()?;
        keyring_core::set_default_store(store);
        Ok(())
    }) {
        Ok(()) => Ok(()),
        Err(message) => Err(HubError::KeychainUnavailable {
            message: message.clone(),
        }),
    }
}

#[cfg(target_os = "windows")]
fn platform_store() -> Result<std::sync::Arc<keyring_core::CredentialStore>, String> {
    let store: std::sync::Arc<keyring_core::CredentialStore> =
        windows_native_keyring_store::Store::new()
            .map_err(|err| format!("Windows Credential Manager is unavailable: {err}"))?;
    Ok(store)
}

#[cfg(target_os = "macos")]
fn platform_store() -> Result<std::sync::Arc<keyring_core::CredentialStore>, String> {
    let store: std::sync::Arc<keyring_core::CredentialStore> =
        apple_native_keyring_store::keychain::Store::new()
            .map_err(|err| format!("macOS Keychain is unavailable: {err}"))?;
    Ok(store)
}

#[cfg(target_os = "linux")]
fn platform_store() -> Result<std::sync::Arc<keyring_core::CredentialStore>, String> {
    let store: std::sync::Arc<keyring_core::CredentialStore> =
        zbus_secret_service_keyring_store::Store::new()
            .map_err(|err| format!("Secret Service is unavailable: {err}"))?;
    Ok(store)
}

/// Map a keyring error to a Hub error without ever echoing secret bytes.
fn map_store_error(op: &str, name: &str, err: keyring_core::Error) -> HubError {
    use keyring_core::Error as E;
    match err {
        E::NoStorageAccess(_) | E::PlatformFailure(_) | E::NoDefaultStore => {
            HubError::KeychainUnavailable {
                message: format!("{op} '{name}': OS keychain is unavailable or locked"),
            }
        }
        // These carry raw stored bytes; deliberately not formatted.
        E::BadDataFormat(..) | E::BadEncoding(..) | E::BadStoreFormat(_) => {
            HubError::KeychainCorrupt {
                message: format!("{op} '{name}': stored value is corrupt"),
            }
        }
        E::TooLong(attribute, limit) => HubError::KeychainUnavailable {
            message: format!(
                "{op} '{name}': '{attribute}' exceeds the OS keychain limit of {limit} bytes"
            ),
        },
        E::NoEntry => HubError::KeychainCorrupt {
            message: format!("{op} '{name}': entry disappeared during the operation"),
        },
        E::Invalid(_, _) | E::Ambiguous(_) | E::NotSupportedByStore(_) => {
            HubError::KeychainUnavailable {
                message: format!("{op} '{name}': {err}"),
            }
        }
        // `keyring_core::Error` is non-exhaustive; never format unknown payloads.
        _ => HubError::KeychainUnavailable {
            message: format!("{op} '{name}': unexpected OS keychain error"),
        },
    }
}

/// Generate a fresh 256-bit master key from the OS CSPRNG.
pub fn generate_master_key() -> HubResult<Secret<[u8; MASTER_KEY_LEN]>> {
    let mut key = [0u8; MASTER_KEY_LEN];
    getrandom::fill(&mut key).map_err(|err| HubError::Internal {
        message: format!("OS CSPRNG failed: {err}"),
    })?;
    Ok(Secret::new(key))
}

/// Load the database master key, creating it on first run.
///
/// `database_exists` must be true when a database file is already present:
/// in that case a missing keychain entry is a hard error, because generating
/// a new key would permanently orphan the existing data.
pub fn load_or_create_master_key(
    store: &dyn SecretStore,
    database_exists: bool,
) -> HubResult<Secret<[u8; MASTER_KEY_LEN]>> {
    match store.get(names::DB_MASTER_KEY)? {
        Some(encoded) => decode_master_key(encoded),
        None if database_exists => Err(HubError::KeychainMissingKey {
            name: names::DB_MASTER_KEY.to_string(),
        }),
        None => {
            let key = generate_master_key()?;
            store.set(
                names::DB_MASTER_KEY,
                Secret::new(hex::encode(key.expose_secret()).into_bytes()),
            )?;
            Ok(key)
        }
    }
}

fn decode_master_key(encoded: Secret<Vec<u8>>) -> HubResult<Secret<[u8; MASTER_KEY_LEN]>> {
    let bytes = hex::decode(encoded.expose_secret()).map_err(|_| corrupt_key_error())?;
    let key: [u8; MASTER_KEY_LEN] = bytes.try_into().map_err(|_| corrupt_key_error())?;
    Ok(Secret::new(key))
}

fn corrupt_key_error() -> HubError {
    HubError::KeychainCorrupt {
        message: format!(
            "keychain entry '{}' is not a valid {}-byte hex key; refusing to regenerate it because that would orphan existing data",
            names::DB_MASTER_KEY,
            MASTER_KEY_LEN
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::secret_store::MemoryStore;

    #[test]
    fn creates_master_key_once_and_reuses_it() {
        let store = MemoryStore::new();
        let first = load_or_create_master_key(&store, false).unwrap();
        let second = load_or_create_master_key(&store, true).unwrap();
        assert_eq!(first.expose_secret(), second.expose_secret());
        assert_eq!(first.expose_secret().len(), MASTER_KEY_LEN);
        assert!(store.contains(names::DB_MASTER_KEY));
    }

    #[test]
    fn key_is_stored_as_hex_not_raw() {
        let store = MemoryStore::new();
        let key = load_or_create_master_key(&store, false).unwrap();
        let stored = store.get(names::DB_MASTER_KEY).unwrap().unwrap();
        assert_eq!(
            stored.expose_secret(),
            hex::encode(key.expose_secret()).as_bytes()
        );
    }

    #[test]
    fn missing_key_with_existing_database_is_an_error_and_writes_nothing() {
        let store = MemoryStore::new();
        let err = load_or_create_master_key(&store, true).unwrap_err();
        assert_eq!(err.code(), crate::error::codes::KEYCHAIN_MISSING_KEY);
        assert!(!store.contains(names::DB_MASTER_KEY));
    }

    #[test]
    fn corrupt_key_is_reported_and_never_regenerated() {
        let store = MemoryStore::new();
        store
            .set(names::DB_MASTER_KEY, Secret::new(b"not-a-key".to_vec()))
            .unwrap();

        let err = load_or_create_master_key(&store, true).unwrap_err();
        assert_eq!(err.code(), crate::error::codes::KEYCHAIN_CORRUPT);

        // The corrupt entry is left untouched for a human recovery flow.
        let stored = store.get(names::DB_MASTER_KEY).unwrap().unwrap();
        assert_eq!(stored.expose_secret(), b"not-a-key");
    }

    #[test]
    fn wrong_length_hex_key_is_corrupt() {
        let store = MemoryStore::new();
        store
            .set(
                names::DB_MASTER_KEY,
                Secret::new(hex::encode([1u8; 16]).into_bytes()),
            )
            .unwrap();
        let err = load_or_create_master_key(&store, true).unwrap_err();
        assert_eq!(err.code(), crate::error::codes::KEYCHAIN_CORRUPT);
    }

    #[test]
    fn generated_keys_differ() {
        let a = generate_master_key().unwrap();
        let b = generate_master_key().unwrap();
        assert_ne!(a.expose_secret(), b.expose_secret());
    }
}
