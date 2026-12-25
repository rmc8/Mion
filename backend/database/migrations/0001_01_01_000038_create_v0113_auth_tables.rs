use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("password_reset_tokens", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("token_hash").unique();
            table.timestamp("expires_at");
            table.timestamp("used_at").nullable();
            table.timestamps();

            table.index(["user_id"]);
        })
        .await?;

    tx.schema()
        .create("passkey_credentials", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.text("credential_id").unique();
            table.text("public_key_cose");
            table.big_integer("sign_count").default(0);
            table.text("transports").nullable();
            table.timestamp("last_used_at").nullable();
            table.timestamps();

            table.index(["user_id"]);
        })
        .await
}
