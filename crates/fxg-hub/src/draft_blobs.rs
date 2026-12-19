//! Content-addressed storage for shared composer-draft attachments.
//!
//! Design: `docs/proposals/2026-11-27-composer-drafts-and-sync.md` §8.2.
//! Blobs live at `<data>/hub/drafts/blobs/<sha256>`; the draft row stores only
//! attachment metadata (`sha256`, file name, MIME type, size). Uploads are
//! limited to inline images (the composer's shareable attachment type) and a
//! bounded size.

use std::io::Write as _;
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use fxg_protocol::client_api::{
    DRAFT_BLOB_MAX_BYTES, UploadDraftBlobRequest, UploadDraftBlobResponse,
};
use fxg_protocol::paths::Paths;
use fxg_protocol::util::uuid_v7;
use sha2::{Digest, Sha256};

use crate::api::ApiError;
use crate::error::HubError;

/// Whether a MIME type is accepted for shared draft blobs (images only).
pub fn allowed_mime_type(mime_type: &str) -> bool {
    let mime = mime_type.trim();
    mime.starts_with("image/")
        && mime.len() > "image/".len()
        && !mime.chars().any(|ch| ch.is_control() || ch.is_whitespace())
}

/// Returns whether `value` is a canonical lowercase SHA-256 hex digest.
pub fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn hash_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hash = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hash.push_str(&format!("{byte:02x}"));
    }
    hash
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> std::io::Result<()> {
    Ok(())
}

/// Stores an uploaded image blob and returns its content address.
pub fn upload_blob(
    paths: &Paths,
    request: &UploadDraftBlobRequest,
) -> Result<UploadDraftBlobResponse, ApiError> {
    if !allowed_mime_type(&request.mime_type) {
        return Err(ApiError::bad_request(
            "draft attachment blobs must have an image/* MIME type",
        ));
    }
    let bytes = BASE64
        .decode(request.data_b64.as_bytes())
        .map_err(|err| ApiError::bad_request(format!("invalid base64 blob: {err}")))?;
    if bytes.len() as u64 > DRAFT_BLOB_MAX_BYTES {
        return Err(ApiError::bad_request(format!(
            "draft attachment blob exceeds {DRAFT_BLOB_MAX_BYTES} bytes"
        )));
    }
    let sha256 = hash_hex(&bytes);
    let dir = paths.drafts_blobs_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|err| ApiError::internal(format!("create draft blob dir: {err}")))?;
    set_mode(&dir, 0o700)
        .map_err(|err| ApiError::internal(format!("secure draft blob dir: {err}")))?;
    let target = dir.join(&sha256);
    if !target.exists() {
        let temp = dir.join(format!(".tmp-{}", uuid_v7()));
        let write_result = (|| -> std::io::Result<()> {
            let mut file = std::fs::File::create(&temp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            set_mode(&temp, 0o600)?;
            std::fs::rename(&temp, &target)
        })();
        if let Err(err) = write_result {
            fxg_protocol::discard_with!(
                std::fs::remove_file(&temp),
                "clean up a failed blob temp file"
            );
            return Err(ApiError::internal(format!("write draft blob: {err}")));
        }
    }
    Ok(UploadDraftBlobResponse {
        sha256,
        size_bytes: bytes.len() as u64,
    })
}

/// Reads a stored blob by SHA-256.
pub fn read_blob(paths: &Paths, sha256: &str) -> Result<Vec<u8>, ApiError> {
    if !is_sha256_hex(sha256) {
        return Err(ApiError::not_found("draft blob not found"));
    }
    let path = paths.drafts_blobs_dir().join(sha256);
    match std::fs::read(&path) {
        Ok(bytes) => Ok(bytes),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            Err(ApiError::not_found("draft blob not found"))
        }
        Err(err) => Err(ApiError::internal(format!("read draft blob: {err}"))),
    }
}

/// Removes blob files that are not referenced by any draft row (including tombstones).
pub async fn gc_blobs(paths: &Paths, db: &fxg_db::Db) -> Result<u64, HubError> {
    let referenced = db.referenced_draft_blobs().await?;
    let dir = paths.drafts_blobs_dir();
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(err) => return Err(err.into()),
    };
    let mut removed = 0;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if is_sha256_hex(&name) && !referenced.contains(name.as_ref()) {
            std::fs::remove_file(&path)?;
            removed += 1;
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fxg_protocol::client_api::{CreateDraftRequest, UploadDraftBlobRequest};
    use fxg_protocol::common::AttachmentMeta;
    use fxg_protocol::paths::Role;

    fn portable() -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().expect("tempdir");
        let paths = Paths::portable(dir.path(), Role::Hub);
        paths.ensure_dirs().expect("dirs");
        (dir, paths)
    }

    #[test]
    fn upload_is_content_addressed_and_validates_mime_and_size() {
        let (_dir, paths) = portable();
        let data = BASE64.encode(b"fake-png");
        let first = upload_blob(
            &paths,
            &UploadDraftBlobRequest {
                data_b64: data.clone(),
                mime_type: "image/png".to_owned(),
            },
        )
        .expect("upload");
        assert_eq!(first.size_bytes, 8);
        let second = upload_blob(
            &paths,
            &UploadDraftBlobRequest {
                data_b64: data,
                mime_type: "image/png".to_owned(),
            },
        )
        .expect("dedupe upload");
        assert_eq!(first.sha256, second.sha256);
        assert_eq!(read_blob(&paths, &first.sha256).expect("read"), b"fake-png");

        let invalid = upload_blob(
            &paths,
            &UploadDraftBlobRequest {
                data_b64: BASE64.encode(b"not an image"),
                mime_type: "text/plain".to_owned(),
            },
        );
        assert!(invalid.is_err());
    }

    #[tokio::test]
    async fn gc_removes_unreferenced_blobs_and_keeps_referenced_ones() {
        let (_dir, paths) = portable();
        let db = fxg_db::Db::open(&paths.db_path(), Role::Hub)
            .await
            .expect("db");
        let referenced = upload_blob(
            &paths,
            &UploadDraftBlobRequest {
                data_b64: BASE64.encode(b"kept"),
                mime_type: "image/png".to_owned(),
            },
        )
        .expect("upload referenced");
        let orphan = upload_blob(
            &paths,
            &UploadDraftBlobRequest {
                data_b64: BASE64.encode(b"orphan"),
                mime_type: "image/png".to_owned(),
            },
        )
        .expect("upload orphan");
        db.create_draft(&CreateDraftRequest {
            title: String::new(),
            body: "body".to_owned(),
            session_id: None,
            project_id: None,
            node_id: None,
            attachments: vec![AttachmentMeta {
                file_name: "kept.png".to_owned(),
                mime_type: "image/png".to_owned(),
                size_bytes: 4,
                local_path: None,
                data_b64: None,
                sha256: Some(referenced.sha256.clone()),
            }],
            origin_device_id: "test".to_owned(),
        })
        .await
        .expect("create draft");

        let removed = gc_blobs(&paths, &db).await.expect("gc");
        assert_eq!(removed, 1);
        assert!(read_blob(&paths, &referenced.sha256).is_ok());
        assert!(read_blob(&paths, &orphan.sha256).is_err());
    }
}
