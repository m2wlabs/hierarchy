//! The secret-store abstraction and its in-memory test double.

use crate::error::HubResult;
use crate::security::Secret;

#[cfg(any(test, feature = "test-support"))]
use std::collections::HashMap;
#[cfg(any(test, feature = "test-support"))]
use std::sync::RwLock;

/// Well-known keychain entries. Names are stable: renaming one orphans data.
pub mod names {
    /// 32 random bytes, hex-encoded. Encrypts the SQLite database (SQLCipher).
    pub const DB_MASTER_KEY: &str = "db-master-key";
    /// Reserved for the encrypted evidence vault (Phase 3/8).
    pub const VAULT_KEY: &str = "vault-key";
    /// Reserved for signing agent tokens (Phase 2 MCP).
    pub const AGENT_TOKEN_SIGNING: &str = "agent-token-signing";
}

/// Storage for secrets outside the database.
///
/// Values are opaque bytes. Real implementations use the OS keychain
/// ([`crate::security::keychain::KeychainStore`]); [`MemoryStore`] exists only
/// for tests.
pub trait SecretStore: Send + Sync {
    /// Read a secret, or `None` when the entry does not exist.
    fn get(&self, name: &str) -> HubResult<Option<Secret<Vec<u8>>>>;

    /// Create or overwrite a secret.
    fn set(&self, name: &str, value: Secret<Vec<u8>>) -> HubResult<()>;

    /// Delete a secret. Deleting a missing entry is not an error.
    fn delete(&self, name: &str) -> HubResult<()>;
}

/// In-memory store for tests only. Never persisted, never used in production.
#[cfg(any(test, feature = "test-support"))]
#[derive(Debug, Default)]
pub struct MemoryStore {
    entries: RwLock<HashMap<String, Vec<u8>>>,
}

#[cfg(any(test, feature = "test-support"))]
impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.entries
            .read()
            .expect("lock poisoned")
            .contains_key(name)
    }
}

#[cfg(any(test, feature = "test-support"))]
impl SecretStore for MemoryStore {
    fn get(&self, name: &str) -> HubResult<Option<Secret<Vec<u8>>>> {
        Ok(self
            .entries
            .read()
            .expect("lock poisoned")
            .get(name)
            .cloned()
            .map(Secret::new))
    }

    fn set(&self, name: &str, value: Secret<Vec<u8>>) -> HubResult<()> {
        self.entries
            .write()
            .expect("lock poisoned")
            .insert(name.to_string(), value.into_inner());
        Ok(())
    }

    fn delete(&self, name: &str) -> HubResult<()> {
        self.entries.write().expect("lock poisoned").remove(name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_round_trips_and_deletes() {
        let store = MemoryStore::new();
        assert!(store.get("a").unwrap().is_none());

        store.set("a", Secret::new(vec![1, 2, 3])).unwrap();
        assert!(store.contains("a"));
        assert_eq!(
            store.get("a").unwrap().unwrap().expose_secret(),
            &vec![1, 2, 3]
        );

        store.set("a", Secret::new(vec![9])).unwrap();
        assert_eq!(store.get("a").unwrap().unwrap().expose_secret(), &vec![9]);

        store.delete("a").unwrap();
        assert!(store.get("a").unwrap().is_none());
        store.delete("a").unwrap(); // idempotent
    }
}
