use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::config::mion::Mion;

/// Creates Mion's runtime directories (`DATA_DIR/db`, `MEDIA_DIR`, `MEDIA_DIR/.tmp`) and verifies writability.
///
/// # Errors
///
/// Returns an `io::Error` if any directory cannot be created or written to.
pub fn ensure_runtime_dirs(config: &Mion, base_path: &Path) -> io::Result<()> {
    let data_dir = resolve_path(base_path, &config.data_dir);
    let media_dir = resolve_path(base_path, &config.media_dir);
    let db_dir = data_dir.join("db");
    let tmp_dir = media_dir.join(".tmp");

    for dir in [&data_dir, &db_dir, &media_dir, &tmp_dir] {
        fs::create_dir_all(dir)?;
        verify_writable(dir)?;
    }

    Ok(())
}

fn resolve_path(base_path: &Path, configured: &str) -> PathBuf {
    let path = PathBuf::from(configured);
    if path.is_absolute() {
        return path;
    }

    base_path.join(path)
}

fn verify_writable(dir: &Path) -> io::Result<()> {
    let probe = dir.join(".mion-write-probe");
    fs::write(&probe, b"")?;
    fs::remove_file(&probe)?;
    Ok(())
}
