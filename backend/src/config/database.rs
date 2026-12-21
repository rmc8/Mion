use laravel::config::database::{ConnectionConfig, Database};
use laravel::config::{self, Env};

const DEFAULT_SQLITE_URL: &str =
    "sqlite://storage/app/mion.sqlite?mode=rwc&journal_mode=wal&synchronous=normal&busy_timeout=5000";

#[config::section]
fn database(env: &Env) -> Database {
    let mut database = Database::from_env(env);
    let url = env
        .get::<String>("DATABASE_URL")
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_SQLITE_URL.to_string());

    let sqlite = ConnectionConfig::new(url).initialize("PRAGMA foreign_keys = ON");
    database.add_connection("sqlite", sqlite).apply_env(env);

    database
}
