use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("tags", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.timestamps();

            table.unique(["user_id", "name"]);
        })
        .await?;

    tx.schema()
        .create("podcast_tags", |table| {
            table.id();
            table.foreign_id("tag_id").constrained().cascade_on_delete();
            table.foreign_id("podcast_id").constrained().cascade_on_delete();
            table.timestamps();

            table.unique(["tag_id", "podcast_id"]);
        })
        .await
}
