use std::io::SeekFrom;
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::UNIX_EPOCH;

use bytes::Bytes;
use futures_util::StreamExt;
use futures_util::stream;
use object_store::{GetOptions, GetRange, ObjectStoreExt, PutPayload, WriteMultipart};
use tokio::fs::{self, File};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use crate::support::storage::{TempFileGuard, sanitize_filename_component};

use super::{
    ByteStream, MULTIPART_CONCURRENCY, MULTIPART_THRESHOLD, MediaStorage, ObjectInfo, STREAM_CHUNK_SIZE, StorageError,
    TEMP_COUNTER, object_error,
};

impl MediaStorage {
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
    pub(super) fn in_memory(prefix: &str) -> Self {
        Self::Object {
            store: Arc::new(object_store::memory::InMemory::new()),
            prefix: super::normalize_prefix(prefix),
        }
    }
}
