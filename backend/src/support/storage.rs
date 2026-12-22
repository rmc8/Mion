use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::config::mion::Mion;

const MAX_COMPONENT_BYTES: usize = 255;

/// RAII guard that removes a staging file when dropped unless explicitly disarmed after rename.
pub struct TempFileGuard {
    path: Option<PathBuf>,
}

impl TempFileGuard {
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Disarms the guard so the file is kept on disk.
    pub fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

/// Creates Mion's runtime directories (`DATA_DIR/db`, `MEDIA_DIR`, `MEDIA_DIR/.tmp`, `MEDIA_DIR/covers`)
/// and verifies writability.
///
/// # Errors
///
/// Returns an `io::Error` if any directory cannot be created or written to.
pub fn ensure_runtime_dirs(config: &Mion, base_path: &Path) -> io::Result<()> {
    let data_dir = resolve_path(base_path, &config.data_dir);
    let media_dir = resolve_path(base_path, &config.media_dir);
    let db_dir = data_dir.join("db");
    let tmp_dir = media_dir.join(".tmp");
    let covers_dir = media_dir.join("covers");

    for dir in [&data_dir, &db_dir, &media_dir, &tmp_dir, &covers_dir] {
        fs::create_dir_all(dir)?;
        verify_writable(dir)?;
    }

    Ok(())
}

/// Resolves a configured directory path relative to `base_path` when it is not absolute.
#[must_use]
pub fn resolve_path(base_path: &Path, configured: &str) -> PathBuf {
    let path = PathBuf::from(configured);
    if path.is_absolute() {
        return path;
    }

    base_path.join(path)
}

/// Sanitizes a single path component and enforces the common 255-byte filesystem limit.
#[must_use]
pub fn sanitize_filename_component(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len().min(MAX_COMPONENT_BYTES));

    for ch in raw.chars() {
        if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            cleaned.push('_');
        } else {
            cleaned.push(ch);
        }
    }

    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        return "file".to_string();
    }

    truncate_utf8_bytes(trimmed, MAX_COMPONENT_BYTES).to_string()
}

/// Sanitizes a base filename and appends an extension while keeping the whole component within
/// the filesystem byte limit.
#[must_use]
pub fn sanitize_filename_with_extension(raw: &str, ext: &str) -> String {
    let ext = ext.trim_start_matches('.');
    let max_base = MAX_COMPONENT_BYTES.saturating_sub(ext.len() + 1);
    let cleaned = sanitize_filename_component(raw);
    let trimmed = truncate_utf8_bytes(&cleaned, max_base).trim().trim_matches('.');
    let base = if trimmed.is_empty() { "file" } else { trimmed };
    format!("{base}.{ext}")
}

/// Maps a media MIME type or URL suffix to an allowlisted audio file extension.
#[must_use]
pub fn extension_from_media_type_or_url(media_type: Option<&str>, raw_url: &str) -> &'static str {
    if let Some(mime) = media_type {
        let base = mime.split(';').next().unwrap_or(mime).trim().to_ascii_lowercase();
        match base.as_str() {
            "audio/mpeg" | "audio/mp3" => return "mp3",
            "audio/mp4" | "audio/x-m4a" | "audio/m4a" => return "m4a",
            "audio/aac" => return "aac",
            "audio/ogg" | "application/ogg" => return "ogg",
            "audio/opus" => return "opus",
            "audio/wav" | "audio/x-wav" => return "wav",
            "audio/flac" => return "flac",
            "audio/webm" => return "webm",
            _ => {}
        }
    }

    let path_part = raw_url.split('?').next().unwrap_or(raw_url);
    if let Some(ext) = Path::new(path_part).extension().and_then(|value| value.to_str()) {
        return match ext.to_ascii_lowercase().as_str() {
            "m4a" => "m4a",
            "mp4" => "mp4",
            "aac" => "aac",
            "ogg" => "ogg",
            "opus" => "opus",
            "wav" => "wav",
            "flac" => "flac",
            "webm" => "webm",
            _ => "mp3",
        };
    }

    "mp3"
}

fn truncate_utf8_bytes(value: &str, max_bytes: usize) -> &str {
    if value.len() <= max_bytes {
        return value;
    }

    let mut end = max_bytes;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }

    &value[..end]
}

fn verify_writable(dir: &Path) -> io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let probe = dir.join(format!(".mion-write-probe-{}-{seq}", std::process::id()));
    fs::write(&probe, b"")?;
    match fs::remove_file(&probe) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_filename_component_should_strip_traversal_and_limit_bytes() {
        assert_eq!(sanitize_filename_component("../../etc/passwd"), "_.._etc_passwd");
        let long_utf8 = "あ".repeat(120); // 360 bytes
        let sanitized = sanitize_filename_component(&long_utf8);
        assert!(sanitized.len() <= MAX_COMPONENT_BYTES);
    }

    #[test]
    fn extension_from_media_type_or_url_should_use_allowlist() {
        assert_eq!(
            extension_from_media_type_or_url(Some("audio/x-m4a; charset=utf-8"), "https://x/a"),
            "m4a"
        );
        assert_eq!(
            extension_from_media_type_or_url(None, "https://x/ep.opus?token=1"),
            "opus"
        );
        assert_eq!(extension_from_media_type_or_url(None, "https://x/ep.exe"), "mp3");
    }

    #[test]
    fn temp_file_guard_should_remove_file_on_drop_unless_disarmed() {
        let dir = std::env::temp_dir();
        let path_removed = dir.join(format!("mion-guard-rm-{}.part", std::process::id()));
        fs::write(&path_removed, b"tmp").expect("write temp file");
        {
            let _guard = TempFileGuard::new(path_removed.clone());
        }
        assert!(!path_removed.exists());

        let path_kept = dir.join(format!("mion-guard-keep-{}.part", std::process::id()));
        fs::write(&path_kept, b"tmp").expect("write temp file");
        {
            let mut guard = TempFileGuard::new(path_kept.clone());
            guard.disarm();
        }
        assert!(path_kept.exists());
        let _ = fs::remove_file(path_kept);
    }
}
