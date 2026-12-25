use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("listening_events", |table| {
            table.string("client_event_id").nullable();
            table.unique(["user_id", "client_event_id"]);
        })
        .await
}
