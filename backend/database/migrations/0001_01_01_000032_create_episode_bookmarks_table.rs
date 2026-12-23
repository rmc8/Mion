use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("episode_bookmarks", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("episode_id").constrained().cascade_on_delete();
            table.integer("position_seconds").default(0);
            table.text("note").nullable();
            table.timestamps();

            table.index(["user_id", "episode_id"]);
        })
        .await
}
