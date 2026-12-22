use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for column in ["persons", "funding", "value", "live_items"] {
        tx.schema()
            .alter("podcasts", |table| {
                table.text(column).nullable();
            })
            .await?;
    }
    for column in ["soundbites", "persons"] {
        tx.schema()
            .alter("episodes", |table| {
                table.text(column).nullable();
            })
            .await?;
    }
    Ok(())
}
