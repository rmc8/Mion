use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("api_keys", |table| {
            table.timestamp("expires_at").nullable();
        })
        .await
}
