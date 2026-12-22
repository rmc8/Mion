use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use bytes::Bytes;
use futures_util::stream::{self, BoxStream, StreamExt};
use object_store::aws::AmazonS3Builder;
use object_store::path::Path as ObjectPath;
use object_store::{GetOptions, GetRange, ObjectStore, ObjectStoreExt, PutPayload, WriteMultipart};
use thiserror::Error;
use tokio::fs::{self, File};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use crate::config::mion::Mion;
use crate::support::storage::{TempFileGuard, resolve_path, sanitize_filename_component};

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
        let mut builder = AmazonS3Builder::from_env()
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

    /// Stores a local file under `key`, streaming multipart uploads for large objects.
    ///
    /// # Errors
    ///
    /// Returns a storage error if reading the source or writing the object fails.
    pub async fn put_file(&self, key: &str, source: &Path) -> Result<u64, StorageError> {
        match self {
            Self::Local { root, .. } => {
                let dest = root.join(key);
                if let Some(parent) = dest.parent() {
                    fs::create_dir_all(parent).await?;
                }
                let size = fs::metadata(source).await?.len();
                if fs::rename(source, &dest).await.is_err() {
                    fs::copy(source, &dest).await?;
                    fs::remove_file(source).await?;
                }
                Ok(size)
            }
            Self::Object { store, .. } => {
                let size = fs::metadata(source).await?.len();
                let path = self.path_for(key)?;
                if size <= MULTIPART_THRESHOLD {
                    let bytes = fs::read(source).await?;
                    store.put(&path, PutPayload::from(bytes)).await.map_err(object_error)?;
                } else {
                    let upload = store.put_multipart(&path).await.map_err(object_error)?;
                    let mut writer = WriteMultipart::new(upload);
                    let mut file = File::open(source).await?;
                    let mut buffer = vec![0u8; STREAM_CHUNK_SIZE];
                    let read_result: std::io::Result<()> = async {
                        loop {
                            let read = file.read(&mut buffer).await?;
                            if read == 0 {
                                break;
                            }
                            writer.write(&buffer[..read]);
                            writer
                                .wait_for_capacity(MULTIPART_CONCURRENCY)
                                .await
                                .map_err(|err| std::io::Error::other(err.to_string()))?;
                        }
                        Ok(())
                    }
                    .await;
                    match read_result {
                        Ok(()) => {
                            writer.finish().await.map_err(object_error)?;
                        }
                        Err(err) => {
                            let _ = writer.abort().await;
                            return Err(StorageError::Io(err));
                        }
                    }
                }
                Ok(size)
            }
        }
    }

    /// Stores small in-memory bytes (such as cached cover images) under `key`.
    ///
    /// # Errors
    ///
    /// Returns a storage error if writing the object fails.
    pub async fn put_bytes(&self, key: &str, bytes: &[u8]) -> Result<(), StorageError> {
        match self {
            Self::Local { root, .. } => {
                let dest = root.join(key);
                if let Some(parent) = dest.parent() {
                    fs::create_dir_all(parent).await?;
                }
                let unique = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
                let temp = dest.with_file_name(format!(
                    ".{}.{}.{}.part",
                    dest.file_name().and_then(|name| name.to_str()).unwrap_or("object"),
                    std::process::id(),
                    unique
                ));
                let mut guard = TempFileGuard::new(temp.clone());
                fs::write(&temp, bytes).await?;
                fs::rename(&temp, &dest).await?;
                guard.disarm();
                Ok(())
            }
            Self::Object { store, .. } => {
                let path = self.path_for(key)?;
                store
                    .put(&path, PutPayload::from(bytes.to_vec()))
                    .await
                    .map_err(object_error)?;
                Ok(())
            }
        }
    }

    /// Returns object metadata (size and strong ETag) or `None` when the object does not exist.
    ///
    /// # Errors
    ///
    /// Returns a storage error if metadata lookup fails for reasons other than absence.
    pub async fn head(&self, stored: &str) -> Result<Option<ObjectInfo>, StorageError> {
        match self {
            Self::Local { .. } => {
                let Some(path) = self.local_path(stored) else {
                    return Ok(None);
                };
                let metadata = match fs::metadata(&path).await {
                    Ok(metadata) => metadata,
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                    Err(err) => return Err(StorageError::Io(err)),
                };
                if !metadata.is_file() {
                    return Ok(None);
                }
                let size = metadata.len();
                let modified = metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |duration| duration.as_secs());
                Ok(Some(ObjectInfo {
                    size,
                    etag: format!("\"{size:x}-{modified:x}\""),
                }))
            }
            Self::Object { store, .. } => {
                let path = self.path_for(stored)?;
                match store.head(&path).await {
                    Ok(meta) => {
                        let etag = meta
                            .e_tag
                            .filter(|value| !value.trim().is_empty())
                            .unwrap_or_else(|| format!("\"{:x}-{:x}\"", meta.size, meta.last_modified.timestamp()));
                        Ok(Some(ObjectInfo { size: meta.size, etag }))
                    }
                    Err(object_store::Error::NotFound { .. }) => Ok(None),
                    Err(err) => Err(StorageError::Object(err.to_string())),
                }
            }
        }
    }

    /// Reads the entire object into memory, or returns `None` when absent.
    ///
    /// # Errors
    ///
    /// Returns a storage error if reading the object fails.
    pub async fn read_bytes(&self, stored: &str) -> Result<Option<Bytes>, StorageError> {
        match self {
            Self::Local { .. } => {
                let Some(path) = self.local_path(stored) else {
                    return Ok(None);
                };
                match fs::read(&path).await {
                    Ok(bytes) => Ok(Some(Bytes::from(bytes))),
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
                    Err(err) => Err(StorageError::Io(err)),
                }
            }
            Self::Object { store, .. } => {
                let path = self.path_for(stored)?;
                match store.get(&path).await {
                    Ok(result) => {
                        let bytes = result
                            .bytes()
                            .await
                            .map_err(|err| StorageError::Object(err.to_string()))?;
                        Ok(Some(bytes))
                    }
                    Err(object_store::Error::NotFound { .. }) => Ok(None),
                    Err(err) => Err(StorageError::Object(err.to_string())),
                }
            }
        }
    }

    /// Streams an inclusive byte range from an object.
    ///
    /// # Errors
    ///
    /// Returns a storage error if the object store request fails.
    pub async fn stream_range(&self, stored: &str, start: u64, end: u64) -> Result<Option<ByteStream>, StorageError> {
        match self {
            Self::Local { .. } => {
                let Some(path) = self.local_path(stored) else {
                    return Ok(None);
                };
                let mut file = match File::open(&path).await {
                    Ok(file) => file,
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                    Err(err) => return Err(StorageError::Io(err)),
                };
                file.seek(SeekFrom::Start(start)).await?;
                let remaining = end.saturating_sub(start).saturating_add(1);
                let body = stream::unfold((file, remaining), |(mut file, remaining)| async move {
                    if remaining == 0 {
                        return None;
                    }
                    let to_read = usize::try_from(remaining.min(STREAM_CHUNK_SIZE as u64)).unwrap_or(STREAM_CHUNK_SIZE);
                    let mut buffer = vec![0u8; to_read];
                    match file.read(&mut buffer).await {
                        Ok(0) => None,
                        Ok(read) => {
                            buffer.truncate(read);
                            let next_remaining = remaining.saturating_sub(read as u64);
                            Some((Ok(Bytes::from(buffer)), (file, next_remaining)))
                        }
                        Err(err) => Some((Err(err), (file, 0))),
                    }
                })
                .boxed();
                Ok(Some(body))
            }
            Self::Object { store, .. } => {
                let path = self.path_for(stored)?;
                let options = GetOptions::new().with_range(Some(GetRange::Bounded(start..end.saturating_add(1))));
                match store.get_opts(&path, options).await {
                    Ok(result) => {
                        let body = result
                            .into_stream()
                            .map(|chunk| chunk.map_err(|err| std::io::Error::other(err.to_string())))
                            .boxed();
                        Ok(Some(body))
                    }
                    Err(object_store::Error::NotFound { .. }) => Ok(None),
                    Err(err) => Err(StorageError::Object(err.to_string())),
                }
            }
        }
    }

    /// Deletes an object; missing objects are treated as already deleted.
    ///
    /// # Errors
    ///
    /// Returns a storage error if deletion fails for reasons other than absence.
    pub async fn delete(&self, stored: &str) -> Result<(), StorageError> {
        match self {
            Self::Local { .. } => {
                let Some(path) = self.local_path(stored) else {
                    return Ok(());
                };
                match fs::remove_file(&path).await {
                    Ok(()) => Ok(()),
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Err(err) => Err(StorageError::Io(err)),
                }
            }
            Self::Object { store, .. } => {
                let path = self.path_for(stored)?;
                match store.delete(&path).await {
                    Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
                    Err(err) => Err(StorageError::Object(err.to_string())),
                }
            }
        }
    }

    /// Materializes an object as a local file for local tooling such as `whisper-cli`.
    ///
    /// For local storage this returns the existing path without copying. For object storage it
    /// downloads the object into `work_dir`. Returns `None` when the object does not exist.
    ///
    /// # Errors
    ///
    /// Returns a storage error if downloading or writing the temporary copy fails.
    pub async fn materialize_to_file(&self, stored: &str, work_dir: &Path) -> Result<Option<PathBuf>, StorageError> {
        match self {
            Self::Local { .. } => {
                let Some(path) = self.local_path(stored) else {
                    return Ok(None);
                };
                if fs::metadata(&path).await.is_ok_and(|meta| meta.is_file()) {
                    Ok(Some(path))
                } else {
                    Ok(None)
                }
            }
            Self::Object { store, .. } => {
                let path = self.path_for(stored)?;
                let result = match store.get(&path).await {
                    Ok(result) => result,
                    Err(object_store::Error::NotFound { .. }) => return Ok(None),
                    Err(err) => return Err(StorageError::Object(err.to_string())),
                };
                fs::create_dir_all(work_dir).await?;
                let leaf = stored.rsplit('/').next().unwrap_or("audio.bin");
                let filename = sanitize_filename_component(leaf);
                let dest = work_dir.join(filename);
                let mut file = File::create(&dest).await?;
                let mut stream = result.into_stream();
                while let Some(chunk) = stream.next().await {
                    let bytes = chunk.map_err(|err| StorageError::Object(err.to_string()))?;
                    if let Err(err) = file.write_all(&bytes).await {
                        drop(file);
                        let _ = fs::remove_file(&dest).await;
                        return Err(StorageError::Io(err));
                    }
                }
                file.flush().await?;
                Ok(Some(dest))
            }
        }
    }

    #[cfg(test)]
    fn in_memory(prefix: &str) -> Self {
        Self::Object {
            store: Arc::new(object_store::memory::InMemory::new()),
            prefix: normalize_prefix(prefix),
        }
    }
}

fn normalize_prefix(raw: &str) -> String {
    raw.trim().trim_matches('/').to_string()
}

fn object_error(err: object_store::Error) -> StorageError {
    StorageError::Object(err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn exercise_backend(storage: &MediaStorage) {
        let payload = b"0123456789";
        storage.put_bytes("covers/1.jpg", payload).await.unwrap();
        let head = storage.head("covers/1.jpg").await.unwrap().expect("object exists");
        assert_eq!(head.size, payload.len() as u64);
        assert!(head.etag.starts_with('"'));
        assert_eq!(
            storage.read_bytes("covers/1.jpg").await.unwrap().as_deref(),
            Some(payload.as_slice())
        );

        let mut stream = storage
            .stream_range("covers/1.jpg", 2, 5)
            .await
            .unwrap()
            .expect("range stream");
        let mut collected = Vec::new();
        while let Some(chunk) = stream.next().await {
            collected.extend_from_slice(&chunk.unwrap());
        }
        assert_eq!(collected, b"2345");

        storage.delete("covers/1.jpg").await.unwrap();
        assert!(storage.head("covers/1.jpg").await.unwrap().is_none());
        assert!(storage.delete("covers/1.jpg").await.is_ok());
    }

    #[tokio::test]
    async fn in_memory_object_storage_should_support_lifecycle_and_ranges() {
        let storage = MediaStorage::in_memory("mion-media");
        exercise_backend(&storage).await;
        let content_type = storage.read_bytes("missing.jpg").await.unwrap();
        assert!(content_type.is_none());
    }

    #[tokio::test]
    async fn object_storage_should_put_file_and_materialize() {
        let storage = MediaStorage::in_memory("prefix");
        let base = std::env::temp_dir().join(format!("mion-storage-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base).await;
        fs::create_dir_all(&base).await.unwrap();
        let source = base.join("source.bin");
        fs::write(&source, b"audio-bytes").await.unwrap();

        let size = storage.put_file("podcasts/1/ep-1.mp3", &source).await.unwrap();
        assert_eq!(size, 11);
        assert!(source.exists());

        let work = base.join("work");
        let materialized = storage
            .materialize_to_file("podcasts/1/ep-1.mp3", &work)
            .await
            .unwrap()
            .expect("materialized file");
        assert_eq!(fs::read(&materialized).await.unwrap(), b"audio-bytes");
        let _ = fs::remove_dir_all(&base).await;
    }

    #[tokio::test]
    async fn local_storage_should_support_legacy_base_paths() {
        let root = std::env::temp_dir().join(format!("mion-local-storage-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root).await;
        let base = root.join("base");
        let media_root = base.join("storage/app/media");
        fs::create_dir_all(&media_root).await.unwrap();
        let legacy_dir = media_root.join("podcasts/1");
        fs::create_dir_all(&legacy_dir).await.unwrap();
        fs::write(legacy_dir.join("legacy.mp3"), b"legacy").await.unwrap();

        let storage = MediaStorage::Local {
            root: media_root.clone(),
            base_path: base.clone(),
        };
        let legacy = storage.head("storage/app/media/podcasts/1/legacy.mp3").await.unwrap();
        assert_eq!(legacy.map(|info| info.size), Some(6));
        let relative = storage.head("podcasts/1/legacy.mp3").await.unwrap();
        assert_eq!(relative.map(|info| info.size), Some(6));
        assert!(storage.local_path("../outside.mp3").is_none());
        assert!(storage.local_path("/etc/passwd").is_none());
        assert!(storage.local_path("podcasts/1/legacy.mp3").is_some());
        let _ = fs::remove_dir_all(&root).await;
    }

    #[test]
    fn from_config_should_reject_missing_bucket_for_s3() {
        let config = Mion {
            data_dir: "data".into(),
            media_dir: "media".into(),
            static_dir: "static".into(),
            poll_interval_seconds: 3600,
            max_parallel_downloads: 2,
            cookie_secure: false,
            allow_private_urls: false,
            oidc_enabled: false,
            oidc_provider_name: String::new(),
            oidc_issuer_url: String::new(),
            oidc_client_id: String::new(),
            oidc_client_secret: String::new(),
            oidc_redirect_uri: String::new(),
            oidc_scopes: String::new(),
            oidc_auto_register: false,
            sponsorblock_enabled: true,
            sponsorblock_api_url: String::new(),
            sponsorblock_categories: String::new(),
            podcastindex_key: String::new(),
            podcastindex_secret: String::new(),
            podcastindex_api_url: String::new(),
            vector_backend: "sqlite".to_string(),
            qdrant_url: String::new(),
            qdrant_api_key: String::new(),
            qdrant_collection: String::new(),
            media_disk: "s3".into(),
            s3_endpoint: String::new(),
            s3_bucket: String::new(),
            s3_region: String::new(),
            s3_access_key_id: String::new(),
            s3_secret_access_key: String::new(),
            s3_prefix: String::new(),
            s3_allow_http: false,
            s3_virtual_hosted_style: false,
            proxy_auth_enabled: false,
            proxy_auth_header: "x-forwarded-user".to_string(),
        };
        let error = MediaStorage::from_config(&config, Path::new("/tmp")).err().unwrap();
        assert!(error.to_string().contains("S3_BUCKET"));
    }
}
