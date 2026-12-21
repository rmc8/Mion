use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("episodes", |table| {
            table.string("transcript_url").nullable();
            table.string("transcript_type").nullable();
            table.string("transcript_language").nullable();
        })
        .await?;

    tx.schema()
        .create("episode_transcripts", |table| {
            table.id();
            table.foreign_id("episode_id").constrained().cascade_on_delete();
            table.string("source").default("podcast_transcript");
            table.string("provider").nullable();
            table.string("language").nullable();
            table.text("content");
            table.text("segments").nullable();
            table.timestamps();

            table.unique(["episode_id"]);
        })
        .await
}
