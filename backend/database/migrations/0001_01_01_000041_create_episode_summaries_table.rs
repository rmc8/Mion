use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("episode_summaries", |table| {
            table.id();
            table
                .foreign_id("episode_id")
                .unique()
                .constrained()
                .cascade_on_delete();
            table.string("method").default("extractive");
            table.string("model").nullable();
            table.text("summary");
            table.timestamps();
        })
        .await
}
