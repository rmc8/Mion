use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("podcasts", |table| {
            table.string("youtube_single_video_id").nullable();
        })
        .await
}
