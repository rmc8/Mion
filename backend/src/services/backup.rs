use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::Utc;
use tokio::fs;

const BACKUP_RETENTION: usize = 7;

/// Returns the on-disk path of the main SQLite database, or `None` for non-SQLite drivers.
pub async fn sqlite_database_path() -> Option<PathBuf> {
    let connection = laravel::db::default_connection().ok()?;
    if !matches!(connection.driver(), laravel::db::Driver::Sqlite) {
        return None;
    }
    let rows = connection.query("PRAGMA database_list").select().await.ok()?;
    for row in rows {
        let name: String = match row.try_get("name") {
            Ok(value) => value,
            Err(_) => continue,
        };
        if name != "main" {
            continue;
        }
        let file: String = match row.try_get("file") {
            Ok(value) => value,
            Err(_) => continue,
        };
        if !file.trim().is_empty() {
            return Some(PathBuf::from(file));
        }
    }
    None
}

async fn vacuum_into(target: &Path) -> Result<(), String> {
    let connection = laravel::db::default_connection().map_err(|err| err.to_string())?;
    connection
        .query("VACUUM INTO ?")
        .bind(target.to_string_lossy().to_string())
        .statement()
        .await
        .map(|_| ())
        .map_err(|err| err.to_string())
}

fn temp_backup_path(dir: &Path, prefix: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    dir.join(format!(".{prefix}-{stamp}.tmp"))
}

async fn prune(dir: &Path) {
    let Ok(mut entries) = fs::read_dir(dir).await else {
        return;
    };
    let mut backups = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("mion-") && name.ends_with(".sqlite") {
            backups.push((name, entry.path()));
        }
    }
    backups.sort_by(|a, b| a.0.cmp(&b.0));
    let remove_count = backups.len().saturating_sub(BACKUP_RETENTION);
    for (_, path) in backups.into_iter().take(remove_count) {
        let _ = fs::remove_file(path).await;
    }
}

/// Creates one daily backup of the SQLite database when today's backup does not exist yet.
///
/// Backups live in `<database directory>/backups/mion-YYYYMMDD.sqlite`, which keeps them on the
/// same persisted volume as the database. The newest [`BACKUP_RETENTION`] files are retained.
pub async fn run_daily_backup() -> Result<Option<PathBuf>, String> {
    let Some(db_path) = sqlite_database_path().await else {
        return Ok(None);
    };
    let Some(parent) = db_path.parent() else {
        return Ok(None);
    };
    let backup_dir = parent.join("backups");
    fs::create_dir_all(&backup_dir)
        .await
        .map_err(|err| format!("failed to create backup directory: {err}"))?;

    let stamp = Utc::now().format("%Y%m%d");
    let target = backup_dir.join(format!("mion-{stamp}.sqlite"));
    if fs::try_exists(&target).await.unwrap_or(false) {
        prune(&backup_dir).await;
        return Ok(None);
    }

    let temp = temp_backup_path(&backup_dir, "daily");
    let _ = fs::remove_file(&temp).await;
    if let Err(err) = vacuum_into(&temp).await {
        let _ = fs::remove_file(&temp).await;
        return Err(format!("VACUUM INTO failed: {err}"));
    }
    if let Err(err) = fs::rename(&temp, &target).await {
        let _ = fs::remove_file(&temp).await;
        return Err(format!("failed to finalize backup: {err}"));
    }
    prune(&backup_dir).await;
    Ok(Some(target))
}

/// Builds a consistent SQLite snapshot in memory for the manual backup download endpoint.
pub async fn snapshot_bytes() -> Result<Option<Vec<u8>>, String> {
    let Some(db_path) = sqlite_database_path().await else {
        return Ok(None);
    };
    let Some(parent) = db_path.parent() else {
        return Ok(None);
    };
    let temp = temp_backup_path(parent, "download");
    let _ = fs::remove_file(&temp).await;
    if let Err(err) = vacuum_into(&temp).await {
        let _ = fs::remove_file(&temp).await;
        return Err(format!("VACUUM INTO failed: {err}"));
    }
    let bytes = fs::read(&temp).await.map_err(|err| err.to_string());
    let _ = fs::remove_file(&temp).await;
    bytes.map(Some)
}
