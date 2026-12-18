//! Encrypted, content-addressed evidence vault (decision D17).
//!
//! * Path: `<data_dir>/vault/<sha256[0..2]>/<sha256>` (SHA-256 of plaintext).
//! * Encryption: AES-256-GCM with the `vault-key` keychain secret (32 random
//!   bytes, hex-encoded, generated on first use; fail closed, no plaintext
//!   fallback).
//! * Nonce handling: every write uses a fresh random 96-bit nonce from the OS
//!   CSPRNG, stored as the first 12 bytes of the blob; the ciphertext plus
//!   16-byte GCM tag follows. The nonce is never reused because blobs are
//!   immutable and content-addressed (same plaintext = same path, written once).
//! * Writes are atomic: temp file in the same directory, fsync, rename.
//! * Reads decrypt and recompute the SHA-256 of the plaintext; any mismatch is
//!   a `vault.corrupt` error.

use std::io::Write;
use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use rusqlite::{Connection, params};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::Hub;
use crate::actor::Actor;
use crate::audit::{self, AuditEntry};
use crate::error::{HubError, HubResult};
use crate::events::{EntityRef, HubEvent};
use crate::ids::{ArtifactId, TaskId};
use crate::security::Secret;
use crate::security::secret_store::names;

pub const VAULT_KEY_LEN: usize = 32;
pub const NONCE_LEN: usize = 12;
pub const DEFAULT_MAX_ARTIFACT_BYTES: usize = 5 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredBlob {
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Artifact {
    pub id: ArtifactId,
    pub evidence_id: Option<String>,
    pub task_id: TaskId,
    pub kind: String,
    pub sha256: String,
    pub size_bytes: i64,
    pub mime: String,
    pub filename: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VaultVerifyReport {
    pub ok: bool,
    pub checked: usize,
    pub missing: Vec<String>,
    pub corrupt: Vec<String>,
}

pub fn vault_dir(hub: &Hub) -> PathBuf {
    hub.data_dir().join("vault")
}

fn key_path(sha: &str) -> HubResult<PathBuf> {
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(HubError::VaultCorrupt {
            message: "vault blob key is not a SHA-256 hex digest".into(),
        });
    }
    Ok(PathBuf::from(&sha[..2]).join(sha))
}

/// Load the vault key, creating it on first use. Fails closed on any keychain
/// error or malformed key: never generates a replacement over existing data.
fn vault_key(hub: &Hub) -> HubResult<[u8; VAULT_KEY_LEN]> {
    match hub.secrets().get(names::VAULT_KEY)? {
        Some(encoded) => {
            let bytes =
                hex::decode(encoded.expose_secret()).map_err(|_| HubError::KeychainCorrupt {
                    message: format!("keychain entry '{}' is not valid hex", names::VAULT_KEY),
                })?;
            let key: [u8; VAULT_KEY_LEN] =
                bytes.try_into().map_err(|_| HubError::KeychainCorrupt {
                    message: format!(
                        "keychain entry '{}' is not a {}-byte key",
                        names::VAULT_KEY,
                        VAULT_KEY_LEN
                    ),
                })?;
            Ok(key)
        }
        None => {
            let mut key = [0u8; VAULT_KEY_LEN];
            getrandom::fill(&mut key)
                .map_err(|err| HubError::internal(format!("OS CSPRNG failed: {err}")))?;
            hub.secrets()
                .set(names::VAULT_KEY, Secret::new(hex::encode(key).into_bytes()))?;
            Ok(key)
        }
    }
}

fn encrypt(key: &[u8; VAULT_KEY_LEN], plaintext: &[u8]) -> HubResult<Vec<u8>> {
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let mut nonce_bytes = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce_bytes)
        .map_err(|err| HubError::internal(format!("OS CSPRNG failed: {err}")))?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|_| HubError::internal("vault encryption failed"))?;
    let mut blob = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    blob.extend_from_slice(&nonce_bytes);
    blob.extend_from_slice(&ciphertext);
    Ok(blob)
}

fn decrypt(key: &[u8; VAULT_KEY_LEN], blob: &[u8]) -> Option<Vec<u8>> {
    if blob.len() <= NONCE_LEN {
        return None;
    }
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let (nonce, ciphertext) = blob.split_at(NONCE_LEN);
    cipher.decrypt(Nonce::from_slice(nonce), ciphertext).ok()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Store plaintext in the vault (idempotent for identical content).
pub fn put(hub: &Hub, plaintext: &[u8]) -> HubResult<StoredBlob> {
    let sha = sha256_hex(plaintext);
    let dir = vault_dir(hub);
    let rel = key_path(&sha)?;
    let target: PathBuf = dir.join(&rel);
    if target.is_file() {
        return Ok(StoredBlob {
            sha256: sha,
            size_bytes: plaintext.len() as u64,
        });
    }
    let key = vault_key(hub)?;
    let blob = encrypt(&key, plaintext)?;
    let parent = target
        .parent()
        .ok_or_else(|| HubError::internal("vault path has no parent"))?;
    std::fs::create_dir_all(parent)
        .map_err(|err| HubError::internal(format!("cannot create vault directory: {err}")))?;
    let mut suffix = [0u8; 8];
    getrandom::fill(&mut suffix)
        .map_err(|err| HubError::internal(format!("OS CSPRNG failed: {err}")))?;
    let tmp = parent.join(format!("{sha}.tmp-{}", hex::encode(suffix)));
    {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|err| HubError::internal(format!("cannot create vault temp file: {err}")))?;
        file.write_all(&blob)
            .map_err(|err| HubError::internal(format!("cannot write vault blob: {err}")))?;
        file.sync_all()
            .map_err(|err| HubError::internal(format!("cannot fsync vault blob: {err}")))?;
    }
    // Atomic publish. A crash before rename leaves only an ignored `.tmp-` file.
    if let Err(err) = std::fs::rename(&tmp, &target) {
        let _ = std::fs::remove_file(&tmp);
        if !target.is_file() {
            return Err(HubError::internal(format!(
                "cannot publish vault blob: {err}"
            )));
        }
    }
    Ok(StoredBlob {
        sha256: sha,
        size_bytes: plaintext.len() as u64,
    })
}

/// Read and authenticate a blob, recomputing the plaintext checksum.
pub fn get(hub: &Hub, sha: &str) -> HubResult<Vec<u8>> {
    let target = vault_dir(hub).join(key_path(sha)?);
    let blob = std::fs::read(&target).map_err(|_| HubError::VaultCorrupt {
        message: format!("missing vault blob {sha}"),
    })?;
    let key = vault_key(hub)?;
    let plaintext = decrypt(&key, &blob).ok_or_else(|| HubError::VaultCorrupt {
        message: format!("vault blob {sha} failed authentication"),
    })?;
    if sha256_hex(&plaintext) != sha {
        return Err(HubError::VaultCorrupt {
            message: format!("vault blob {sha} failed its integrity check"),
        });
    }
    Ok(plaintext)
}

/// Read a blob encrypted with a different key (used by key-mismatch tests).
pub fn get_with_key(hub: &Hub, sha: &str, key: &[u8; VAULT_KEY_LEN]) -> HubResult<Vec<u8>> {
    let target = vault_dir(hub).join(key_path(sha)?);
    let blob = std::fs::read(&target).map_err(|_| HubError::VaultCorrupt {
        message: format!("missing vault blob {sha}"),
    })?;
    let plaintext = decrypt(key, &blob).ok_or_else(|| HubError::VaultCorrupt {
        message: "wrong vault key".into(),
    })?;
    if sha256_hex(&plaintext) != sha {
        return Err(HubError::VaultCorrupt {
            message: "integrity check failed".into(),
        });
    }
    Ok(plaintext)
}

/// File content of a stored artifact, decrypted and checksum-verified.
pub fn get_artifact(hub: &Hub, artifact_id: ArtifactId) -> HubResult<(Artifact, Vec<u8>)> {
    let artifact = hub
        .db()
        .read(|conn| get_artifact_in_conn(conn, artifact_id))?
        .ok_or_else(|| HubError::InvalidInput {
            field: Some("artifact_id".into()),
            message: format!("artifact not found: {artifact_id}"),
        })?;
    let bytes = get(hub, &artifact.sha256)?;
    Ok((artifact, bytes))
}

/// Decrypted artifact bytes as standard base64 (for UI viewers).
pub fn get_artifact_base64(hub: &Hub, artifact_id: ArtifactId) -> HubResult<(Artifact, String)> {
    use base64::Engine as _;
    let (artifact, bytes) = get_artifact(hub, artifact_id)?;
    Ok((
        artifact,
        base64::engine::general_purpose::STANDARD.encode(bytes),
    ))
}

pub fn get_artifact_in_conn(conn: &Connection, id: ArtifactId) -> HubResult<Option<Artifact>> {
    use rusqlite::OptionalExtension;
    Ok(conn
        .query_row(
            "SELECT id, evidence_id, task_id, kind, sha256, size_bytes, mime, filename, created_at
             FROM evidence_artifacts WHERE id = ?1",
            [id.to_string()],
            artifact_from_row,
        )
        .optional()?)
}

pub fn artifacts_for_task(conn: &Connection, task_id: TaskId) -> HubResult<Vec<Artifact>> {
    let mut stmt = conn.prepare(
        "SELECT id, evidence_id, task_id, kind, sha256, size_bytes, mime, filename, created_at
         FROM evidence_artifacts WHERE task_id = ?1 ORDER BY created_at, id",
    )?;
    let rows = stmt
        .query_map([task_id.to_string()], artifact_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn artifact_for_evidence(conn: &Connection, evidence_id: &str) -> HubResult<Option<Artifact>> {
    use rusqlite::OptionalExtension;
    Ok(conn
        .query_row(
            "SELECT id, evidence_id, task_id, kind, sha256, size_bytes, mime, filename, created_at
             FROM evidence_artifacts WHERE evidence_id = ?1 ORDER BY created_at DESC LIMIT 1",
            [evidence_id],
            artifact_from_row,
        )
        .optional()?)
}

fn artifact_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Artifact> {
    Ok(Artifact {
        id: row.get::<_, String>(0)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
        })?,
        evidence_id: row.get(1)?,
        task_id: row.get::<_, String>(2)?.parse().map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, Box::new(err))
        })?,
        kind: row.get(3)?,
        sha256: row.get(4)?,
        size_bytes: row.get(5)?,
        mime: row.get(6)?,
        filename: row.get(7)?,
        created_at: row.get(8)?,
    })
}

/// Insert an artifact row inside the caller's transaction.
#[allow(clippy::too_many_arguments)]
pub fn insert_artifact_in_tx(
    tx: &rusqlite::Transaction<'_>,
    evidence_id: Option<&str>,
    task_id: TaskId,
    kind: &str,
    stored: &StoredBlob,
    mime: &str,
    filename: Option<&str>,
    now: i64,
) -> HubResult<Artifact> {
    let id = ArtifactId::new();
    tx.execute(
        "INSERT INTO evidence_artifacts
            (id, evidence_id, task_id, kind, sha256, size_bytes, mime, filename, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            id.to_string(),
            evidence_id,
            task_id.to_string(),
            kind,
            stored.sha256,
            stored.size_bytes as i64,
            mime,
            filename,
            now
        ],
    )?;
    Ok(Artifact {
        id,
        evidence_id: evidence_id.map(str::to_string),
        task_id,
        kind: kind.to_string(),
        sha256: stored.sha256.clone(),
        size_bytes: stored.size_bytes as i64,
        mime: mime.to_string(),
        filename: filename.map(str::to_string),
        created_at: now,
    })
}

/// Scan the vault for missing or corrupt blobs and verify every artifact row.
pub fn verify(hub: &Hub) -> HubResult<VaultVerifyReport> {
    let root = vault_dir(hub);
    let mut report = VaultVerifyReport {
        ok: true,
        ..Default::default()
    };
    let key = vault_key(hub).ok();

    if root.is_dir() {
        for entry in walk_files(&root)? {
            let Some(name) = entry.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.contains(".tmp-") || !entry.is_file() {
                continue;
            }
            report.checked += 1;
            let readable = key.as_ref().is_some_and(|key| {
                std::fs::read(&entry)
                    .ok()
                    .and_then(|blob| decrypt(key, &blob))
                    .is_some_and(|plain| sha256_hex(&plain) == name)
            });
            if !readable {
                report.corrupt.push(name.to_string());
            }
        }
    }

    let shas: Vec<String> = hub.db().read(|conn| {
        let mut stmt = conn.prepare("SELECT DISTINCT sha256 FROM evidence_artifacts")?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    })?;
    for sha in shas {
        if !root
            .join(Path::new(&sha[..2.min(sha.len())]))
            .join(&sha)
            .is_file()
            && !report.missing.contains(&sha)
        {
            report.missing.push(sha);
        }
    }
    report.ok = report.missing.is_empty() && report.corrupt.is_empty();
    if !report.ok {
        hub.events().publish(HubEvent::new(
            hub.clock().now_ms(),
            "vault.integrity_failed",
            EntityRef::new("hub", "vault"),
            json!({ "missing": report.missing, "corrupt": report.corrupt }),
        ));
    }
    Ok(report)
}

fn walk_files(dir: &Path) -> HubResult<Vec<PathBuf>> {
    let mut files = Vec::new();
    let entries = std::fs::read_dir(dir)
        .map_err(|err| HubError::internal(format!("cannot read vault directory: {err}")))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(walk_files(&path)?);
        } else {
            files.push(path);
        }
    }
    Ok(files)
}

/// Decrypt an artifact to a human-chosen path (human-only, audited, validated).
pub fn export(
    hub: &Hub,
    artifact_id: ArtifactId,
    destination: &str,
    actor: &Actor,
) -> HubResult<PathBuf> {
    if !actor.is_human() {
        return Err(HubError::Forbidden {
            action: "export evidence".into(),
            actor: actor.kind.as_str().into(),
        });
    }
    let destination = destination.trim();
    if destination.is_empty() {
        return Err(HubError::InvalidInput {
            field: Some("path".into()),
            message: "export path is empty".into(),
        });
    }
    let dest = PathBuf::from(destination);
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if !parent.is_dir() {
        return Err(HubError::InvalidInput {
            field: Some("path".into()),
            message: format!("export directory does not exist: {}", parent.display()),
        });
    }
    let canonical_parent = std::fs::canonicalize(parent)
        .map_err(|err| HubError::invalid_input(format!("bad export path: {err}")))?;
    let data_dir =
        std::fs::canonicalize(hub.data_dir()).unwrap_or_else(|_| hub.data_dir().to_path_buf());
    if canonical_parent.starts_with(&data_dir) {
        return Err(HubError::InvalidInput {
            field: Some("path".into()),
            message: "refusing to export inside Hierarchy's data directory".into(),
        });
    }
    let (artifact, bytes) = get_artifact(hub, artifact_id)?;
    let final_path = canonical_parent.join(
        dest.file_name()
            .ok_or_else(|| HubError::invalid_input("export path has no file name"))?,
    );
    if final_path.is_dir() {
        return Err(HubError::InvalidInput {
            field: Some("path".into()),
            message: "export path is a directory".into(),
        });
    }
    let tmp = final_path.with_extension("hierarchy-export-tmp");
    std::fs::write(&tmp, &bytes)
        .map_err(|err| HubError::internal(format!("cannot write export file: {err}")))?;
    std::fs::rename(&tmp, &final_path)
        .map_err(|err| HubError::internal(format!("cannot publish export file: {err}")))?;
    let now = hub.clock().now_ms();
    hub.db().write(|tx| {
        audit::append(
            tx,
            AuditEntry::new(
                now,
                actor.kind.audit_type(),
                "evidence.exported",
                "artifact",
            )
            .entity_id(artifact.id.to_string())
            .payload(json!({ "sha256": artifact.sha256, "size": artifact.size_bytes })),
        )?;
        Ok(())
    })?;
    Ok(final_path)
}

/// Convert a stored artifact into JSON metadata.
pub fn artifact_json(artifact: &Artifact) -> serde_json::Value {
    json!({
        "id": artifact.id.to_string(),
        "evidence_id": artifact.evidence_id,
        "task_id": artifact.task_id.to_string(),
        "kind": artifact.kind,
        "sha256": artifact.sha256,
        "size_bytes": artifact.size_bytes,
        "mime": artifact.mime,
        "filename": artifact.filename,
        "created_at": artifact.created_at,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::clock::FakeClock;
    use crate::db::Db;
    use crate::security::{MemoryStore, Secret};

    fn test_hub() -> (Hub, tempfile::TempDir) {
        let data = tempfile::tempdir().unwrap();
        let db = Db::open_in_memory(&Secret::new([31u8; 32])).unwrap();
        db.migrate(0).unwrap();
        let hub = Hub::new(
            db,
            Arc::new(FakeClock::new(1_000)),
            Box::new(MemoryStore::new()),
            data.path().to_path_buf(),
        );
        (hub, data)
    }

    fn blob_path(hub: &Hub, sha: &str) -> PathBuf {
        vault_dir(hub).join(&sha[..2]).join(sha)
    }

    #[test]
    fn roundtrip_and_verify() {
        let (hub, _data) = test_hub();
        let stored = put(&hub, b"secret artifact bytes").unwrap();
        assert_eq!(stored.sha256, sha256_hex(b"secret artifact bytes"));
        assert_eq!(stored.size_bytes, 21);
        assert_eq!(get(&hub, &stored.sha256).unwrap(), b"secret artifact bytes");
        let report = verify(&hub).unwrap();
        assert!(report.ok, "{report:?}");
        assert_eq!(report.checked, 1);
        assert!(report.missing.is_empty());
        assert!(report.corrupt.is_empty());
        // Never store plaintext on disk.
        let raw = std::fs::read(blob_path(&hub, &stored.sha256)).unwrap();
        assert!(!raw.windows(6).any(|w| w == b"secret"));
    }

    #[test]
    fn tamper_detection() {
        let (hub, _data) = test_hub();
        let stored = put(&hub, b"tamper me").unwrap();
        let path = blob_path(&hub, &stored.sha256);
        let mut raw = std::fs::read(&path).unwrap();
        let last = raw.len() - 1;
        raw[last] ^= 0xFF;
        std::fs::write(&path, raw).unwrap();

        let err = get(&hub, &stored.sha256).unwrap_err();
        assert_eq!(err.code(), "vault.corrupt");
        let report = verify(&hub).unwrap();
        assert!(!report.ok);
        assert!(report.corrupt.contains(&stored.sha256), "{report:?}");
    }

    #[test]
    fn wrong_key_is_rejected() {
        let (hub, _data) = test_hub();
        let stored = put(&hub, b"keyed").unwrap();
        let err = get_with_key(&hub, &stored.sha256, &[7u8; VAULT_KEY_LEN]).unwrap_err();
        assert_eq!(err.code(), "vault.corrupt");
    }

    #[test]
    fn large_file_roundtrip() {
        let (hub, _data) = test_hub();
        let data = vec![0xA5u8; 2 * 1024 * 1024 + 17];
        let stored = put(&hub, &data).unwrap();
        assert_eq!(stored.size_bytes as usize, data.len());
        assert_eq!(get(&hub, &stored.sha256).unwrap(), data);
        let report = verify(&hub).unwrap();
        assert!(report.ok);
        assert_eq!(report.checked, 1);
    }

    #[test]
    fn atomic_write_leaves_no_temp_and_ignores_crash_leftovers() {
        let (hub, _data) = test_hub();
        let stored = put(&hub, b"atomic").unwrap();
        let path = blob_path(&hub, &stored.sha256);
        let parent = path.parent().unwrap();
        let leftovers: Vec<_> = std::fs::read_dir(parent)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");

        // A crash before rename leaves a `.tmp-` file; verify ignores it and
        // reads still use the published blob.
        let stray = parent.join(format!("{}.tmp-deadbeef", stored.sha256));
        std::fs::write(&stray, b"partial garbage").unwrap();
        let report = verify(&hub).unwrap();
        assert!(report.ok, "{report:?}");
        assert_eq!(report.checked, 1);
        assert_eq!(get(&hub, &stored.sha256).unwrap(), b"atomic");
        // Identical content is idempotent and keeps one published blob.
        let again = put(&hub, b"atomic").unwrap();
        assert_eq!(again.sha256, stored.sha256);
    }

    #[test]
    fn missing_blob_is_reported() {
        let (hub, _data) = test_hub();
        let stored = put(&hub, b"will vanish").unwrap();
        let task_id = TaskId::new();
        hub.db()
            .write(|tx| {
                let ws = crate::ids::WorkspaceId::new();
                let project = crate::ids::ProjectId::new();
                let plan = crate::ids::PlanVersionId::new();
                let stage = crate::ids::StageId::new();
                let phase = crate::ids::PhaseId::new();
                tx.execute(
                    "INSERT INTO workspaces (id, name, status, created_at, updated_at) VALUES (?1, 'ws', 'active', 0, 0)",
                    [ws.to_string()],
                )?;
                tx.execute(
                    "INSERT INTO projects (id, workspace_id, name, slug, status, created_at, updated_at) VALUES (?1, ?2, 'proj', 'proj', 'active', 0, 0)",
                    rusqlite::params![project.to_string(), ws.to_string()],
                )?;
                tx.execute(
                    "INSERT INTO plan_versions (id, project_id, version, spec_hash, created_at) VALUES (?1, ?2, 1, 'hash', 0)",
                    rusqlite::params![plan.to_string(), project.to_string()],
                )?;
                tx.execute(
                    "INSERT INTO stages (id, plan_version_id, ordinal, name) VALUES (?1, ?2, 1, 'stage')",
                    rusqlite::params![stage.to_string(), plan.to_string()],
                )?;
                tx.execute(
                    "INSERT INTO phases (id, stage_id, ordinal, name) VALUES (?1, ?2, 1, 'phase')",
                    rusqlite::params![phase.to_string(), stage.to_string()],
                )?;
                tx.execute(
                    "INSERT INTO tasks (id, phase_id, ordinal, title, min_tier, created_at, updated_at) VALUES (?1, ?2, 1, 'task', 'worker', 0, 0)",
                    rusqlite::params![task_id.to_string(), phase.to_string()],
                )?;
                insert_artifact_in_tx(
                    tx,
                    None,
                    task_id,
                    "log_output",
                    &stored,
                    "text/plain",
                    Some("log.txt"),
                    10,
                )
                .unwrap();
                Ok(())
            })
            .unwrap();
        std::fs::remove_file(blob_path(&hub, &stored.sha256)).unwrap();
        let report = verify(&hub).unwrap();
        assert!(!report.ok);
        assert!(report.missing.contains(&stored.sha256), "{report:?}");
    }
}
