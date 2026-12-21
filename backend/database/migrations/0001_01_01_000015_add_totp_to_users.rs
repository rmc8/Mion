use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.string("totp_secret").nullable();
            table.timestamp("totp_enabled_at").nullable();
            table.text("totp_recovery_codes").nullable();
        })
        .await
}
