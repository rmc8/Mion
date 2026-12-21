use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("podcast_settings", |table| {
            table.text("exclude_keywords").nullable();
        })
        .await
}
