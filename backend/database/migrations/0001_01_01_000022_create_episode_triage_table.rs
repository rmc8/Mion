use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("episode_triages", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("episode_id").constrained().cascade_on_delete();
            table.timestamp("archived_at").nullable();
            table.timestamps();

            table.unique(["user_id", "episode_id"]);
            table.index(["user_id", "archived_at"]);
        })
        .await
}
