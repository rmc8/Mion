use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("podcasts", |table| {
            table.boolean("is_local").default(false);
        })
        .await?;
    tx.schema()
        .alter("episodes", |table| {
            table.string("source_filename").nullable();
        })
        .await
}
