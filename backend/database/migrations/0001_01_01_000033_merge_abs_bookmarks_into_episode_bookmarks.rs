use laravel::db::{self, Transaction};

/// Copies Audiobookshelf-compatible bookmarks into `episode_bookmarks` and drops the legacy table.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    db::query!(
        tx,
        "INSERT INTO episode_bookmarks (user_id, episode_id, position_seconds, note, created_at, updated_at) \
         SELECT b.user_id, b.episode_id, b.time_seconds, NULLIF(TRIM(b.title), ''), b.created_at, b.updated_at \
         FROM abs_bookmarks b \
         WHERE NOT EXISTS ( \
             SELECT 1 FROM episode_bookmarks e \
             WHERE e.user_id = b.user_id AND e.episode_id = b.episode_id AND e.position_seconds = b.time_seconds \
         )"
    )
    .update()
    .await?;
    tx.schema().drop_if_exists("abs_bookmarks").await
}
