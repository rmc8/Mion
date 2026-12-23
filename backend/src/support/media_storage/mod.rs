use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use bytes::Bytes;
use futures_util::stream::BoxStream;
use object_store::ObjectStore;
use object_store::path::Path as ObjectPath;
use thiserror::Error;

use crate::config::mion::Mion;
use crate::support::storage::resolve_path;

const STREAM_CHUNK_SIZE: usize = 64 * 1024;
const MULTIPART_THRESHOLD: u64 = 8 * 1024 * 1024;
const MULTIPART_CONCURRENCY: usize = 4;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("media storage configuration error: {0}")]
    Config(String),
    #[error("media storage I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("object storage error: {0}")]
    Object(String),
}

#[derive(Debug, Clone)]
pub struct ObjectInfo {
    pub size: u64,
    pub etag: String,
}

pub type ByteStream = BoxStream<'static, Result<Bytes, std::io::Error>>;

/// Abstraction over local media storage and S3-compatible object storage.
#[derive(Clone)]
pub enum MediaStorage {
    Local {
        root: PathBuf,
        base_path: PathBuf,
    },
    Object {
        store: Arc<dyn ObjectStore>,
        prefix: String,
    },
}

mod ops;
#[cfg(test)]
mod tests;

impl MediaStorage {
    /// Builds the configured media storage backend (`local` by default, or `s3`).
    ///
    /// # Errors
    ///
    /// Returns a configuration error when `MEDIA_DISK` is unknown or required S3 settings are missing.
    pub fn from_config(config: &Mion, base_path: &Path) -> Result<Self, StorageError> {
        let disk = config.media_disk.trim().to_ascii_lowercase();
        if disk.is_empty() || disk == "local" {
            return Ok(Self::Local {
                root: resolve_path(base_path, &config.media_dir),
                base_path: base_path.to_path_buf(),
            });
        }
        if disk != "s3" {
            return Err(StorageError::Config(format!(
                "unsupported MEDIA_DISK '{disk}' (expected 'local' or 's3')"
            )));
        }

        let bucket = config.s3_bucket.trim();
        if bucket.is_empty() {
            return Err(StorageError::Config(
                "S3_BUCKET is required when MEDIA_DISK=s3".to_string(),
            ));
        }
        let region = {
            let trimmed = config.s3_region.trim();
            if trimmed.is_empty() { "us-east-1" } else { trimmed }
        };
        let mut builder = object_store::aws::AmazonS3Builder::from_env()
            .with_bucket_name(bucket)
            .with_region(region)
            .with_allow_http(config.s3_allow_http)
            .with_virtual_hosted_style_request(config.s3_virtual_hosted_style);
        let endpoint = config.s3_endpoint.trim();
        if !endpoint.is_empty() {
            builder = builder.with_endpoint(endpoint);
        }
        let access_key = config.s3_access_key_id.trim();
        let secret_key = config.s3_secret_access_key.trim();
        if !access_key.is_empty() || !secret_key.is_empty() {
            if access_key.is_empty() || secret_key.is_empty() {
                return Err(StorageError::Config(
                    "S3_ACCESS_KEY_ID and S3_SECRET_ACCESS_KEY must be set together".to_string(),
                ));
            }
            builder = builder
                .with_access_key_id(access_key)
                .with_secret_access_key(secret_key);
        }
        let store = builder
            .build()
            .map_err(|err| StorageError::Config(format!("failed to configure S3 storage: {err}")))?;
        Ok(Self::Object {
            store: Arc::new(store),
            prefix: normalize_prefix(&config.s3_prefix),
        })
    }

    /// Returns the local filesystem path for a stored key when this backend is local.
    ///
    /// Rejects keys containing parent-directory or absolute components.
    #[must_use]
    pub fn local_path(&self, stored: &str) -> Option<PathBuf> {
        let (root, base_path) = match self {
            Self::Local { root, base_path } => (root, base_path),
            Self::Object { .. } => return None,
        };
        let raw = Path::new(stored.trim());
        if raw.as_os_str().is_empty()
            || raw.components().any(|component| {
                matches!(
                    component,
                    std::path::Component::ParentDir | std::path::Component::RootDir | std::path::Component::Prefix(_)
                )
            })
        {
            return None;
        }
        let base_candidate = base_path.join(raw);
        if base_candidate.starts_with(root) {
            return Some(base_candidate);
        }
        Some(root.join(raw))
    }

    fn path_for(&self, stored: &str) -> Result<ObjectPath, StorageError> {
        let Self::Object { prefix, .. } = self else {
            return Err(StorageError::Config(
                "object path requested for local storage".to_string(),
            ));
        };
        let key = stored.trim().trim_start_matches('/');
        if key.is_empty() {
            return Err(StorageError::Config("storage key must not be empty".to_string()));
        }
        let full = if prefix.is_empty() {
            key.to_string()
        } else {
            format!("{prefix}/{key}")
        };
        ObjectPath::parse(&full).map_err(|err| StorageError::Config(format!("invalid storage key: {err}")))
    }
}

fn normalize_prefix(raw: &str) -> String {
    raw.trim().trim_matches('/').to_string()
}

fn object_error(err: object_store::Error) -> StorageError {
    StorageError::Object(err.to_string())
}
