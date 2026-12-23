use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("episode_shares", |table| {
            table.timestamp("expires_at").nullable().change();
        })
        .await
}
