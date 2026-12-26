use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("api_keys", |table| {
            table.string("scope").default("full");
        })
        .await?;

    tx.schema()
        .create("pairing_codes", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name").default("MionMobile");
            table.string("token_hash").unique();
            table.timestamp("expires_at");
            table.timestamp("used_at").nullable();
            table.timestamps();

            table.index(["user_id"]);
        })
        .await
}
