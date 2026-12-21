use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("favorite_podcasts", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("podcast_id").constrained().cascade_on_delete();
            table.timestamps();

            table.unique(["user_id", "podcast_id"]);
        })
        .await?;

    tx.schema()
        .create("favorite_episodes", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("episode_id").constrained().cascade_on_delete();
            table.timestamps();

            table.unique(["user_id", "episode_id"]);
        })
        .await
}
