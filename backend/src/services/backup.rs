use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::Utc;
use futures_util::StreamExt as _;
use laravel::config::database::ConnectionConfig;
use tokio::fs;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

const BACKUP_RETENTION: usize = 7;
const PRE_RESTORE_RETENTION: usize = 3;
const RESTORE_MAX_BYTES: usize = 512 * 1024 * 1024;
const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";
const REQUIRED_TABLES: [&str; 6] = [
    "users",
    "podcasts",
    "episodes",
    "subscriptions",
    "api_keys",
    "migrations",
];
const REQUIRED_MIGRATION: &str = "0001_01_01_000046_add_api_key_scopes_and_pairing_codes";

#[derive(Debug)]
pub enum RestoreError {
    TooLarge,
    Invalid(String),
    Io(String),
}

impl std::error::Error for RestoreError {}

impl std::fmt::Display for RestoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => write!(
                formatter,
                "Backup upload exceeds the maximum size of {} MB.",
                RESTORE_MAX_BYTES / (1024 * 1024)
            ),
            Self::Invalid(message) | Self::Io(message) => formatter.write_str(message),
        }
    }
}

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

async fn prune_matching(dir: &Path, prefix: &str, keep: usize) {
    let Ok(mut entries) = fs::read_dir(dir).await else {
        return;
    };
    let mut backups = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(prefix) && name.ends_with(".sqlite") {
            backups.push((name, entry.path()));
        }
    }
    backups.sort_by(|a, b| a.0.cmp(&b.0));
    let remove_count = backups.len().saturating_sub(keep);
    for (_, path) in backups.into_iter().take(remove_count) {
        let _ = fs::remove_file(path).await;
    }
}

async fn prune(dir: &Path) {
    prune_matching(dir, "mion-", BACKUP_RETENTION).await;
}

/// Creates one daily backup of the SQLite database when today's backup does not exist yet.
///
/// Backups live in `<database directory>/backups/mion-YYYYMMDD.sqlite`, which keeps them on the
/// same persisted volume as the database. The newest [`BACKUP_RETENTION`] files are retained.
///
/// # Errors
///
/// Returns a message when the backup directory, snapshot, or rename fails.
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
///
/// # Errors
///
/// Returns a message when the database path or snapshot operation fails.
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

fn sibling_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

async fn validate_restore_file(path: &Path) -> Result<(), RestoreError> {
    let mut file = fs::File::open(path)
        .await
        .map_err(|err| RestoreError::Io(format!("failed to read upload: {err}")))?;
    let mut header = [0u8; 16];
    if file.read_exact(&mut header).await.is_err() || &header != SQLITE_MAGIC {
        return Err(RestoreError::Invalid(
            "Uploaded file is not a SQLite database.".to_string(),
        ));
    }
    drop(file);

    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().map_or_else(|_| path.to_path_buf(), |dir| dir.join(path))
    };
    let file_url = url::Url::from_file_path(&absolute)
        .map_err(|()| RestoreError::Invalid("Database path cannot be converted to a SQLite URL.".to_string()))?;
    let url = format!("sqlite://{}?mode=ro", file_url.path());
    let connection = laravel::db::manager()
        .connect(ConnectionConfig::new(url))
        .map_err(|err| RestoreError::Invalid(format!("Uploaded database cannot be opened: {err}")))?;

    let rows = connection
        .query("PRAGMA integrity_check")
        .select()
        .await
        .map_err(|err| RestoreError::Invalid(format!("Uploaded database failed integrity check: {err}")))?;
    let integrity = rows
        .first()
        .and_then(|row| row.try_get::<String>("integrity_check").ok())
        .unwrap_or_default();
    if integrity != "ok" {
        return Err(RestoreError::Invalid(format!(
            "Uploaded database failed integrity check: {integrity}"
        )));
    }

    let tables: Vec<String> = connection
        .query("SELECT name FROM sqlite_master WHERE type = 'table'")
        .select()
        .await
        .map_err(|err| RestoreError::Invalid(format!("Uploaded database schema cannot be read: {err}")))?
        .iter()
        .filter_map(|row| row.try_get::<String>("name").ok())
        .collect();
    let missing: Vec<&str> = REQUIRED_TABLES
        .iter()
        .copied()
        .filter(|table| !tables.iter().any(|name| name == table))
        .collect();
    if !missing.is_empty() {
        return Err(RestoreError::Invalid(format!(
            "Uploaded database is missing required tables: {}",
            missing.join(", ")
        )));
    }
    let migrations: Vec<String> = connection
        .query("SELECT migration FROM migrations")
        .select()
        .await
        .map_err(|err| RestoreError::Invalid(format!("Uploaded database migration state cannot be read: {err}")))?
        .iter()
        .filter_map(|row| row.try_get::<String>("migration").ok())
        .collect();
    if !migrations.iter().any(|migration| migration == REQUIRED_MIGRATION) {
        return Err(RestoreError::Invalid(format!(
            "Uploaded database predates required migration {REQUIRED_MIGRATION}."
        )));
    }
    Ok(())
}

/// Streams an uploaded SQLite backup into a temp file, validates it, then swaps it into place.
///
/// The live connection is disconnected, the previous database is snapshotted under
/// `<db dir>/backups/pre-restore-*.sqlite`, and the validated upload replaces the database file.
///
/// # Errors
///
/// Returns [`RestoreError`] when the upload is too large, is not a compatible Mion database, or
/// cannot be written/swapped.
pub async fn restore_from_body(body: axum::body::Body, db_path: &Path) -> Result<(), RestoreError> {
    let Some(parent) = db_path.parent() else {
        return Err(RestoreError::Io("Database directory is unavailable.".to_string()));
    };
    fs::create_dir_all(parent)
        .await
        .map_err(|err| RestoreError::Io(format!("failed to prepare restore directory: {err}")))?;
    let staged = temp_backup_path(parent, "restore");
    let _ = fs::remove_file(&staged).await;

    let mut file = fs::File::create(&staged)
        .await
        .map_err(|err| RestoreError::Io(format!("failed to stage upload: {err}")))?;
    let mut stream = body.into_data_stream();
    let mut written: usize = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|err| RestoreError::Io(format!("failed to read upload: {err}")))?;
        written = written.saturating_add(chunk.len());
        if written > RESTORE_MAX_BYTES {
            let _ = file.shutdown().await;
            drop(file);
            let _ = fs::remove_file(&staged).await;
            return Err(RestoreError::TooLarge);
        }
        if let Err(err) = file.write_all(&chunk).await {
            let _ = file.shutdown().await;
            drop(file);
            let _ = fs::remove_file(&staged).await;
            return Err(RestoreError::Io(format!("failed to write upload: {err}")));
        }
    }
    if let Err(err) = file.shutdown().await {
        let _ = fs::remove_file(&staged).await;
        return Err(RestoreError::Io(format!("failed to finalize upload: {err}")));
    }
    drop(file);

    if let Err(error) = validate_restore_file(&staged).await {
        let _ = fs::remove_file(&staged).await;
        return Err(error);
    }

    let _maintenance_guard = crate::services::scheduler::lock_maintenance().await;
    let backup_dir = parent.join("backups");
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let safety = backup_dir.join(format!("pre-restore-{stamp}.sqlite"));
    if let Err(err) = fs::create_dir_all(&backup_dir).await {
        let _ = fs::remove_file(&staged).await;
        return Err(RestoreError::Io(format!("failed to create backup directory: {err}")));
    }
    if let Err(err) = vacuum_into(&safety).await {
        let _ = fs::remove_file(&staged).await;
        return Err(RestoreError::Io(format!("failed to snapshot current database: {err}")));
    }
    prune_matching(&backup_dir, "pre-restore-", PRE_RESTORE_RETENTION).await;

    let manager = laravel::db::manager();
    let connection_name = manager.default_connection_name();
    manager.disconnect(&connection_name);
    manager.purge(&connection_name);

    let result = swap_database_file(&staged, db_path).await;
    if result.is_err() {
        let _ = fs::remove_file(&staged).await;
    }
    manager.purge(&connection_name);
    result.map_err(RestoreError::Io)?;
    if let Err(error) = laravel::db::migrate().await {
        manager.disconnect(&connection_name);
        manager.purge(&connection_name);
        let rollback = swap_database_file(&safety, db_path).await;
        manager.purge(&connection_name);
        return Err(RestoreError::Invalid(if rollback.is_ok() {
            format!("Restored database migration failed: {error}")
        } else {
            format!("Restored database migration failed and rollback failed: {error}")
        }));
    }
    Ok(())
}

/// Replaces `db_path` with `staged`, moving SQLite sidecars with the old database so a failed
/// swap can be rolled back without losing WAL contents.
async fn swap_database_file(staged: &Path, db_path: &Path) -> Result<(), String> {
    let Some(parent) = db_path.parent() else {
        return Err("Database directory is unavailable.".to_string());
    };
    let rollback = temp_backup_path(parent, "restore-rollback");
    let wal = sibling_with_suffix(db_path, "-wal");
    let shm = sibling_with_suffix(db_path, "-shm");
    let rollback_wal = sibling_with_suffix(&rollback, "-wal");
    let rollback_shm = sibling_with_suffix(&rollback, "-shm");

    let had_current = fs::try_exists(db_path)
        .await
        .map_err(|err| format!("failed to inspect current database: {err}"))?;
    if had_current {
        fs::rename(db_path, &rollback)
            .await
            .map_err(|err| format!("failed to set current database aside: {err}"))?;
        if fs::try_exists(&wal)
            .await
            .map_err(|err| format!("failed to inspect WAL: {err}"))?
        {
            let _ = fs::rename(&wal, &rollback_wal).await;
        }
        if fs::try_exists(&shm)
            .await
            .map_err(|err| format!("failed to inspect SHM: {err}"))?
        {
            let _ = fs::rename(&shm, &rollback_shm).await;
        }
    }
    if let Err(err) = fs::rename(staged, db_path).await {
        if had_current {
            let _ = fs::rename(&rollback, db_path).await;
            let _ = fs::rename(&rollback_wal, &wal).await;
            let _ = fs::rename(&rollback_shm, &shm).await;
        }
        return Err(format!("failed to install restored database: {err}"));
    }
    if had_current {
        let _ = fs::remove_file(&rollback).await;
        let _ = fs::remove_file(&rollback_wal).await;
        let _ = fs::remove_file(&rollback_shm).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{RestoreError, swap_database_file, validate_restore_file};
    use laravel::config::database::ConnectionConfig;

    #[tokio::test]
    async fn prune_matching_keeps_only_the_newest_files() {
        let dir = std::env::temp_dir().join(format!("mion-backup-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        for name in [
            "pre-restore-1.sqlite",
            "pre-restore-2.sqlite",
            "pre-restore-3.sqlite",
            "pre-restore-4.sqlite",
        ] {
            std::fs::write(dir.join(name), b"x").expect("write backup");
        }
        std::fs::write(dir.join("mion-20260101.sqlite"), b"x").expect("write daily backup");
        super::prune_matching(&dir, "pre-restore-", 3).await;
        assert!(!dir.join("pre-restore-1.sqlite").exists());
        assert!(dir.join("pre-restore-2.sqlite").exists());
        assert!(dir.join("pre-restore-3.sqlite").exists());
        assert!(dir.join("pre-restore-4.sqlite").exists());
        assert!(dir.join("mion-20260101.sqlite").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[laravel::test(app = crate::testing::create)]
    async fn validate_restore_file_checks_sqlite_header_integrity_and_required_tables(_app: laravel::Application) {
        let dir = std::env::temp_dir().join(format!("mion-backup-validate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");

        let valid_path = dir.join("valid backup.sqlite");
        let file_url = url::Url::from_file_path(&valid_path).expect("file url");
        let valid_url = format!("sqlite://{}?mode=rwc", file_url.path());
        let connection = laravel::db::manager()
            .connect(ConnectionConfig::new(valid_url))
            .expect("create on-demand sqlite");
        for statement in [
            "CREATE TABLE users (id INTEGER PRIMARY KEY)",
            "CREATE TABLE podcasts (id INTEGER PRIMARY KEY)",
            "CREATE TABLE episodes (id INTEGER PRIMARY KEY)",
            "CREATE TABLE subscriptions (id INTEGER PRIMARY KEY)",
            "CREATE TABLE api_keys (id INTEGER PRIMARY KEY)",
            "CREATE TABLE migrations (id INTEGER PRIMARY KEY, migration TEXT NOT NULL, batch INTEGER NOT NULL)",
            "INSERT INTO migrations (migration, batch) VALUES ('0001_01_01_000046_add_api_key_scopes_and_pairing_codes', 1)",
        ] {
            connection.query(statement).statement().await.expect("create table");
        }
        drop(connection);
        validate_restore_file(&valid_path)
            .await
            .expect("valid schema should pass");

        let partial_path = dir.join("partial.sqlite");
        let connection = laravel::db::manager()
            .connect(ConnectionConfig::new(format!(
                "sqlite://{}?mode=rwc",
                partial_path.display()
            )))
            .expect("create partial sqlite");
        connection
            .query("CREATE TABLE users (id INTEGER PRIMARY KEY)")
            .statement()
            .await
            .expect("create table");
        drop(connection);
        let error = validate_restore_file(&partial_path)
            .await
            .expect_err("partial schema should fail");
        assert!(matches!(error, RestoreError::Invalid(message) if message.contains("missing required tables")));

        let garbage_path = dir.join("garbage.sqlite");
        std::fs::write(&garbage_path, b"not sqlite").expect("write garbage");
        let error = validate_restore_file(&garbage_path)
            .await
            .expect_err("garbage should fail");
        assert!(matches!(error, RestoreError::Invalid(message) if message.contains("not a SQLite database")));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn swap_database_file_replaces_the_database_and_removes_sidecars() {
        let dir = std::env::temp_dir().join(format!("mion-backup-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let db_path = dir.join("mion.sqlite");
        let staged = dir.join(".restore.tmp");
        std::fs::write(&db_path, b"old-db").expect("write old db");
        std::fs::write(&staged, b"new-db").expect("write staged db");
        std::fs::write(dir.join("mion.sqlite-wal"), b"wal").expect("write wal");
        std::fs::write(dir.join("mion.sqlite-shm"), b"shm").expect("write shm");

        swap_database_file(&staged, &db_path)
            .await
            .expect("swap should succeed");

        assert_eq!(std::fs::read(&db_path).expect("read db"), b"new-db");
        assert!(!staged.exists());
        assert!(!dir.join("mion.sqlite-wal").exists());
        assert!(!dir.join("mion.sqlite-shm").exists());
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .expect("dir")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(".restore-rollback"))
            .collect();
        assert!(leftovers.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn swap_database_file_keeps_the_current_database_when_staged_is_missing() {
        let dir = std::env::temp_dir().join(format!("mion-backup-swap-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        let db_path = dir.join("mion.sqlite");
        std::fs::write(&db_path, b"old-db").expect("write old db");
        std::fs::write(dir.join("mion.sqlite-wal"), b"wal").expect("write wal");
        std::fs::write(dir.join("mion.sqlite-shm"), b"shm").expect("write shm");

        assert!(swap_database_file(&dir.join(".missing"), &db_path).await.is_err());
        assert_eq!(std::fs::read(&db_path).expect("read db"), b"old-db");
        assert_eq!(
            std::fs::read(dir.join("mion.sqlite-wal")).expect("wal preserved"),
            b"wal"
        );
        assert_eq!(
            std::fs::read(dir.join("mion.sqlite-shm")).expect("shm preserved"),
            b"shm"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
