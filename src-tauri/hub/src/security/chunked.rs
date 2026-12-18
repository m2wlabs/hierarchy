//! Chunked secret storage for large credentials.
//!
//! Windows Credential Manager rejects credentials over ~2,560 bytes. Large
//! OAuth/JWT/DPoP payloads are therefore encoded and split into chunks of at
//! most [`CHUNK_UTF16_LIMIT`] UTF-16 code units. The index entry stores
//! `HBC1 <generation> <count>`; every chunk lives at `<name>#<gen>#<i>`.
//! Chunks are written before the index, and the index is swapped atomically
//! from the reader's point of view, so a partial write never corrupts the
//! previous value.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use crate::error::{HubError, HubResult};
use crate::security::Secret;
use crate::security::SecretStore;

/// Maximum UTF-16 code units stored in one OS keychain entry.
pub const CHUNK_UTF16_LIMIT: usize = 900;

const INDEX_PREFIX: &str = "HBC1";

fn chunk_key(name: &str, generation: &str, index: usize) -> String {
    format!("{name}#{generation}#{index}")
}

fn parse_index(text: &str) -> Option<(&str, usize)> {
    let mut parts = text.split_whitespace();
    if parts.next()? != INDEX_PREFIX {
        return None;
    }
    let generation = parts.next()?;
    let count: usize = parts.next()?.parse().ok()?;
    if parts.next().is_some() || generation.is_empty() || count == 0 {
        return None;
    }
    Some((generation, count))
}

/// Split text into pieces of at most `limit` UTF-16 code units.
pub fn split_utf16_chunks(text: &str, limit: usize) -> Vec<String> {
    let limit = limit.max(1);
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut units = 0usize;
    for ch in text.chars() {
        let len = ch.len_utf16();
        if units + len > limit && !current.is_empty() {
            chunks.push(std::mem::take(&mut current));
            units = 0;
        }
        current.push(ch);
        units += len;
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

fn random_generation() -> HubResult<String> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|err| HubError::internal(err.to_string()))?;
    Ok(hex::encode(bytes))
}

/// Store `bytes` under `name`, chunked to stay below the OS keychain limit.
pub fn put_chunked(store: &dyn SecretStore, name: &str, bytes: &[u8]) -> HubResult<()> {
    let encoded = URL_SAFE_NO_PAD.encode(bytes);
    let chunks = split_utf16_chunks(&encoded, CHUNK_UTF16_LIMIT);
    if chunks.is_empty() {
        return Err(HubError::invalid_input("chunked secret must not be empty"));
    }
    let generation = random_generation()?;

    let previous = store.get(name)?;
    for (index, chunk) in chunks.iter().enumerate() {
        store.set(
            &chunk_key(name, &generation, index),
            Secret::new(chunk.as_bytes().to_vec()),
        )?;
    }
    let index_value = format!("{INDEX_PREFIX} {generation} {}", chunks.len());
    store.set(name, Secret::new(index_value.into_bytes()))?;

    if let Some(previous) = previous
        && let Ok(text) = std::str::from_utf8(previous.expose_secret())
        && let Some((old_generation, old_count)) = parse_index(text)
        && old_generation != generation
    {
        for index in 0..old_count {
            let _ = store.delete(&chunk_key(name, old_generation, index));
        }
    }
    Ok(())
}

/// Read a chunked secret. Plain (non-index) entries are returned unchanged so
/// this is also a drop-in replacement for legacy single-entry secrets.
pub fn get_chunked(store: &dyn SecretStore, name: &str) -> HubResult<Option<Secret<Vec<u8>>>> {
    let Some(entry) = store.get(name)? else {
        return Ok(None);
    };
    let raw = entry.expose_secret();
    let Ok(text) = std::str::from_utf8(raw) else {
        return Ok(Some(Secret::new(raw.clone())));
    };
    let Some((generation, count)) = parse_index(text) else {
        return Ok(Some(Secret::new(raw.clone())));
    };

    let mut encoded = String::new();
    for index in 0..count {
        let key = chunk_key(name, generation, index);
        let Some(chunk) = store.get(&key)? else {
            return Err(HubError::KeychainCorrupt {
                message: format!("credential '{name}' chunk {index} is missing"),
            });
        };
        let text =
            std::str::from_utf8(chunk.expose_secret()).map_err(|_| HubError::KeychainCorrupt {
                message: format!("credential '{name}' chunk {index} is not text"),
            })?;
        encoded.push_str(text);
    }
    let bytes =
        URL_SAFE_NO_PAD
            .decode(encoded.as_bytes())
            .map_err(|_| HubError::KeychainCorrupt {
                message: format!("credential '{name}' has invalid encoding"),
            })?;
    Ok(Some(Secret::new(bytes)))
}

/// Delete a secret and all its chunks (idempotent).
pub fn delete_chunked(store: &dyn SecretStore, name: &str) -> HubResult<()> {
    if let Some(entry) = store.get(name)?
        && let Ok(text) = std::str::from_utf8(entry.expose_secret())
        && let Some((generation, count)) = parse_index(text)
    {
        for index in 0..count {
            store.delete(&chunk_key(name, generation, index))?;
        }
    }
    store.delete(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::MemoryStore;
    use serde_json::json;

    fn utf16_len(bytes: &[u8]) -> usize {
        std::str::from_utf8(bytes)
            .map(|text| text.encode_utf16().count())
            .unwrap_or(usize::MAX)
    }

    #[test]
    fn chunks_respect_utf16_limit_for_bmp_and_astral() {
        let text = format!("{}{}", "a".repeat(899), "😀tail");
        let chunks = split_utf16_chunks(&text, CHUNK_UTF16_LIMIT);
        for chunk in &chunks {
            assert!(chunk.encode_utf16().count() <= CHUNK_UTF16_LIMIT);
        }
        assert_eq!(chunks.concat(), text);
    }

    #[test]
    fn four_kb_jwt_and_dpop_payload_round_trips_under_chunk_limit() {
        // Synthetic payload larger than 4 KB containing a JWT-shaped token, a
        // refresh token and a DPoP JWK.
        let jwt = format!(
            "eyJhbGciOiJFUzI1NiJ9.{}.{}",
            URL_SAFE_NO_PAD.encode("s".repeat(3200)),
            URL_SAFE_NO_PAD.encode("g".repeat(900))
        );
        let payload = serde_json::to_vec(&json!({
            "kind": "oauth",
            "access_token": jwt,
            "refresh_token": format!("rt_{}", "x".repeat(600)),
            "dpop_secret_b64": URL_SAFE_NO_PAD.encode([7u8; 32]),
            "dpop_jwk": {
                "kty": "EC",
                "crv": "P-256",
                "x": URL_SAFE_NO_PAD.encode([1u8; 32]),
                "y": URL_SAFE_NO_PAD.encode([2u8; 32])
            }
        }))
        .unwrap();
        assert!(payload.len() > 4096, "payload must exceed 4 KB");

        let store = MemoryStore::new();
        let name = "provider:test:cred";
        put_chunked(&store, name, &payload).unwrap();

        let index = store.get(name).unwrap().expect("index entry must exist");
        let index_text = std::str::from_utf8(index.expose_secret())
            .unwrap()
            .to_string();
        let (generation, count) = parse_index(&index_text).expect("valid index");
        assert!(count >= 6, "4 KB payload must span multiple chunks");

        for i in 0..count {
            let key = chunk_key(name, generation, i);
            let chunk = store.get(&key).unwrap().expect("chunk must exist");
            assert!(
                utf16_len(chunk.expose_secret()) <= CHUNK_UTF16_LIMIT,
                "chunk {i} exceeds the UTF-16 chunk limit"
            );
        }

        let read = get_chunked(&store, name).unwrap().unwrap();
        assert_eq!(read.expose_secret(), &payload);

        // Overwrite with a smaller value and ensure the old chunks are removed.
        let small = b"small payload";
        put_chunked(&store, name, small).unwrap();
        assert!(
            !store.contains(&chunk_key(name, generation, 0)),
            "old generation chunks must be deleted"
        );
        assert_eq!(
            get_chunked(&store, name).unwrap().unwrap().expose_secret(),
            small
        );

        delete_chunked(&store, name).unwrap();
        assert!(!store.contains(name));
        assert!(get_chunked(&store, name).unwrap().is_none());
        delete_chunked(&store, name).unwrap();
    }

    #[test]
    fn missing_chunk_is_reported_as_keychain_corrupt() {
        let store = MemoryStore::new();
        put_chunked(&store, "provider:x:cred", &[9u8; 4096]).unwrap();
        let index = store.get("provider:x:cred").unwrap().unwrap();
        let text = std::str::from_utf8(index.expose_secret())
            .unwrap()
            .to_string();
        let (generation, _) = parse_index(&text).unwrap();
        store
            .delete(&chunk_key("provider:x:cred", generation, 0))
            .unwrap();
        let err = get_chunked(&store, "provider:x:cred").unwrap_err();
        assert_eq!(err.code(), "keychain.corrupt");
    }

    #[test]
    fn plain_entries_are_read_backwards_compatibly() {
        let store = MemoryStore::new();
        store
            .set("legacy", Secret::new(b"raw-bytes".to_vec()))
            .unwrap();
        assert_eq!(
            get_chunked(&store, "legacy")
                .unwrap()
                .unwrap()
                .expose_secret(),
            b"raw-bytes"
        );
    }
}
