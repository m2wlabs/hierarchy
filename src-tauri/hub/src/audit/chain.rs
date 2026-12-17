//! Hash-chain primitives for the audit log.
//!
//! Canonical record (the exact bytes that are hashed):
//!
//! ```text
//! hash = SHA-256( prev_hash_ascii || 0x00 || canonical_record_utf8 )
//! ```
//!
//! - `prev_hash_ascii`: the previous record's lowercase hex hash (64 ASCII
//!   bytes). The genesis record uses 64 `0` characters.
//! - `canonical_record_utf8`: compact JSON of [`CanonicalRecord`], serialized by
//!   `serde_json` with struct fields in declaration order and no whitespace.
//!   The payload is a parsed JSON value, so object keys are sorted (serde_json's
//!   default map ordering), making the bytes deterministic.

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// `prev_hash` of the first audit record: 64 zero characters.
pub const GENESIS_PREV_HASH: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

/// The record fields covered by the hash, in canonical order.
///
/// `seq` is excluded because SQLite assigns it; `hash` is the output.
#[derive(Debug, Serialize)]
pub struct CanonicalRecord<'a> {
    pub id: &'a str,
    pub ts: i64,
    pub actor_type: &'a str,
    pub actor_id: Option<&'a str>,
    pub action: &'a str,
    pub entity_type: &'a str,
    pub entity_id: Option<&'a str>,
    pub workspace_id: Option<&'a str>,
    pub project_id: Option<&'a str>,
    pub payload: &'a Value,
}

impl CanonicalRecord<'_> {
    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("canonical record is always serializable")
    }
}

/// Compute the chain hash for a canonical record.
pub fn compute_hash(prev_hash: &str, canonical_record: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(prev_hash.as_bytes());
    hasher.update([0u8]);
    hasher.update(canonical_record);
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Fixed vector: pins the canonical bytes and the hash. Changing field
    /// order, separators or the hash formula breaks this test on purpose.
    #[test]
    fn fixed_vector() {
        let payload = json!({"b": "x", "a": 1});
        let record = CanonicalRecord {
            id: "018f0000-0000-7000-8000-000000000001",
            ts: 1_700_000_000_000,
            actor_type: "system",
            actor_id: None,
            action: "app.first_run",
            entity_type: "app",
            entity_id: None,
            workspace_id: None,
            project_id: None,
            payload: &payload,
        };

        let bytes = record.to_bytes();
        assert_eq!(
            String::from_utf8(bytes.clone()).unwrap(),
            r#"{"id":"018f0000-0000-7000-8000-000000000001","ts":1700000000000,"actor_type":"system","actor_id":null,"action":"app.first_run","entity_type":"app","entity_id":null,"workspace_id":null,"project_id":null,"payload":{"a":1,"b":"x"}}"#
        );
        assert_eq!(
            compute_hash(GENESIS_PREV_HASH, &bytes),
            "8d7600bf2fe648529e835849fd4734dbdf29e7d0a68ef698fcf93807b808f777"
        );
    }

    #[test]
    fn hash_changes_with_prev_hash_and_record() {
        let a = compute_hash(GENESIS_PREV_HASH, b"{}");
        let b = compute_hash(GENESIS_PREV_HASH, b"{\"a\":1}");
        let c = compute_hash(&"1".repeat(64), b"{}");
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.len(), 64);
    }
}
