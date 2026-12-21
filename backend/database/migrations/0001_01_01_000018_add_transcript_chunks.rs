use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("transcript_chunks", |table| {
            table.id();
            table.foreign_id("episode_id").constrained().cascade_on_delete();
            table.integer("chunk_index");
            table.double("start_time").default(0.0);
            table.double("end_time").nullable();
            table.text("content");
            table.text("embedding").nullable();
            table.string("embedding_model").nullable();
            table.integer("dimension").nullable();
            table.timestamps();

            table.unique(["episode_id", "chunk_index"]);
            table.index(["episode_id"]);
        })
        .await
}
