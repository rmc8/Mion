use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.string("role").default("user");
            table.timestamp("disabled_at").nullable();
        })
        .await?;

    tx.schema()
        .create("api_keys", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("key_prefix");
            table.string("key_hash").unique();
            table.timestamp("last_used_at").nullable();
            table.timestamp("revoked_at").nullable();
            table.timestamps();

            table.index(["user_id", "revoked_at"]);
        })
        .await?;

    tx.schema()
        .create("invites", |table| {
            table.id();
            table.string("code_hash").unique();
            table.string("role").default("user");
            table
                .foreign_id("created_by")
                .nullable()
                .references("users")
                .null_on_delete();
            table.timestamp("expires_at");
            table.timestamp("accepted_at").nullable();
            table.timestamps();
        })
        .await
}
