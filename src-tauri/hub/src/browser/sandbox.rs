//! Isolated browser sandbox inside Hierarchy's AppData directory (B6).
//!
//! Layout (NEVER inside the user's target Git workspace):
//! ```text
//! <data_dir>/browser_sandbox/
//!   ├── profiles/<session_id>/
//!   └── sessions/<session_id>/
//!        ├── uploads/      (single-segment filenames; auto-wiped on cross-origin nav & close)
//!        ├── downloads/    (quarantined non-executable files; max 50 MB; SHA-256 checksummed)
//!        └── keyframes/    (low-FPS JPEG replay frames; max 120 frames/session)
//! ```

use std::path::{Component, Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::error::{HubError, HubResult};
use crate::ids::BrowserSessionId;

pub const MAX_DOWNLOAD_BYTES: u64 = 50 * 1024 * 1024;
pub const MAX_KEYFRAMES_PER_SESSION: usize = 120;

#[derive(Debug, Clone)]
pub struct SessionSandbox {
    pub root: PathBuf,
    pub profile_dir: PathBuf,
    pub uploads_dir: PathBuf,
    pub downloads_dir: PathBuf,
    pub keyframes_dir: PathBuf,
}

impl SessionSandbox {
    pub fn for_session(data_dir: &Path, session_id: BrowserSessionId) -> HubResult<Self> {
        let base = data_dir.join("browser_sandbox");
        let sid = session_id.to_string();
        let profile_dir = base.join("profiles").join(&sid);
        let root = base.join("sessions").join(&sid);
        let uploads_dir = root.join("uploads");
        let downloads_dir = root.join("downloads");
        let keyframes_dir = root.join("keyframes");

        for dir in [&profile_dir, &uploads_dir, &downloads_dir, &keyframes_dir] {
            std::fs::create_dir_all(dir).map_err(|err| {
                HubError::internal(format!(
                    "cannot create browser sandbox directory {}: {err}",
                    dir.display()
                ))
            })?;
        }

        Ok(Self {
            root,
            profile_dir,
            uploads_dir,
            downloads_dir,
            keyframes_dir,
        })
    }

    /// Validate a single-segment filename (blocks `..`, path separators, drive prefixes,
    /// NUL bytes, and symlinks) and return its path inside `uploads/`.
    pub fn resolve_staged_upload(&self, filename: &str) -> HubResult<PathBuf> {
        let safe_name = validate_single_segment_filename(filename)?;
        let candidate = self.uploads_dir.join(&safe_name);
        if !candidate.exists() {
            return Err(HubError::InvalidInput {
                field: Some("staged_filename".into()),
                message: format!(
                    "staged upload file '{safe_name}' does not exist in session sandbox"
                ),
            });
        }
        let meta = std::fs::symlink_metadata(&candidate).map_err(|err| HubError::InvalidInput {
            field: Some("staged_filename".into()),
            message: format!("cannot inspect staged file '{safe_name}': {err}"),
        })?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(HubError::InvalidInput {
                field: Some("staged_filename".into()),
                message: format!(
                    "staged upload '{safe_name}' must be a regular file (symlinks rejected)"
                ),
            });
        }
        let canonical_dir = std::fs::canonicalize(&self.uploads_dir)
            .map_err(|err| HubError::internal(format!("cannot canonicalize uploads dir: {err}")))?;
        let canonical_file = std::fs::canonicalize(&candidate)
            .map_err(|err| HubError::internal(format!("cannot canonicalize upload file: {err}")))?;
        if !canonical_file.starts_with(&canonical_dir) {
            return Err(HubError::InvalidInput {
                field: Some("staged_filename".into()),
                message: "staged upload escapes sandbox uploads directory".into(),
            });
        }
        Ok(canonical_file)
    }

    /// Stage bytes into `uploads/<filename>` (used by `browser_upload_stage` or tests).
    pub fn stage_upload_bytes(&self, filename: &str, bytes: &[u8]) -> HubResult<PathBuf> {
        let safe_name = validate_single_segment_filename(filename)?;
        std::fs::create_dir_all(&self.uploads_dir)
            .map_err(|err| HubError::internal(format!("cannot ensure uploads dir: {err}")))?;
        let target = self.uploads_dir.join(&safe_name);
        std::fs::write(&target, bytes)
            .map_err(|err| HubError::internal(format!("cannot write staged upload: {err}")))?;
        Ok(target)
    }

    /// Wipe all staged files in `uploads/` (called on cross-origin navigation and session close).
    pub fn wipe_uploads(&self) -> HubResult<usize> {
        let mut removed = 0usize;
        if !self.uploads_dir.exists() {
            return Ok(0);
        }
        for entry in std::fs::read_dir(&self.uploads_dir)
            .map_err(|err| HubError::internal(format!("cannot read uploads dir: {err}")))?
        {
            let entry = entry
                .map_err(|err| HubError::internal(format!("cannot read upload entry: {err}")))?;
            let path = entry.path();
            if path.is_dir() {
                let _ = std::fs::remove_dir_all(&path);
            } else {
                let _ = std::fs::remove_file(&path);
            }
            removed += 1;
        }
        Ok(removed)
    }

    /// Quarantine a downloaded file inside `downloads/` after size and extension validation.
    pub fn store_download(
        &self,
        filename: &str,
        url: &str,
        bytes: &[u8],
    ) -> HubResult<(PathBuf, String)> {
        let safe_name = validate_single_segment_filename(filename)?;
        let _needs_approval = super::policy::check_download_allowed(&safe_name, url)?;
        if bytes.len() as u64 > MAX_DOWNLOAD_BYTES {
            return Err(HubError::BrowserDownloadBlocked {
                filename: safe_name,
                reason: format!(
                    "download size {} exceeds {} byte limit",
                    bytes.len(),
                    MAX_DOWNLOAD_BYTES
                ),
            });
        }
        std::fs::create_dir_all(&self.downloads_dir)
            .map_err(|err| HubError::internal(format!("cannot ensure downloads dir: {err}")))?;
        let target = self.downloads_dir.join(&safe_name);
        std::fs::write(&target, bytes)
            .map_err(|err| HubError::internal(format!("cannot write download: {err}")))?;
        let sha = hex::encode(Sha256::digest(bytes));
        Ok((target, sha))
    }

    /// Store a timestamped JPEG replay keyframe, enforcing the 120-frame cap per session.
    pub fn store_keyframe(
        &self,
        index: usize,
        timestamp_ms: i64,
        jpeg_bytes: &[u8],
    ) -> HubResult<Option<PathBuf>> {
        if index >= MAX_KEYFRAMES_PER_SESSION {
            return Ok(None);
        }
        std::fs::create_dir_all(&self.keyframes_dir)
            .map_err(|err| HubError::internal(format!("cannot ensure keyframes dir: {err}")))?;
        let name = format!("frame_{index:04}_{timestamp_ms}.jpg");
        let path = self.keyframes_dir.join(name);
        std::fs::write(&path, jpeg_bytes)
            .map_err(|err| HubError::internal(format!("cannot write keyframe: {err}")))?;
        Ok(Some(path))
    }

    /// Tear down ephemeral profile & uploads directory on session close (keeps keyframes
    /// until evicted or exported).
    pub fn cleanup_on_close(&self) {
        let _ = self.wipe_uploads();
        if self.profile_dir.exists() {
            let _ = std::fs::remove_dir_all(&self.profile_dir);
        }
    }
}

/// Ensures `filename` is a strict single path segment with no traversal, separators,
/// Windows drive letters, or control characters.
pub fn validate_single_segment_filename(filename: &str) -> HubResult<String> {
    let trimmed = filename.trim();
    if trimmed.is_empty()
        || trimmed.len() > 255
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed == "."
        || trimmed == ".."
    {
        return Err(HubError::InvalidInput {
            field: Some("filename".into()),
            message: format!("invalid single-segment sandbox filename '{filename}'"),
        });
    }
    let mut components = Path::new(trimmed).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(_)), None) => Ok(trimmed.to_string()),
        _ => Err(HubError::InvalidInput {
            field: Some("filename".into()),
            message: format!("filename '{filename}' must be a single path segment"),
        }),
    }
}
