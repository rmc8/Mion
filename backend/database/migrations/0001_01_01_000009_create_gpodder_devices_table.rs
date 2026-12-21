use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("gpodder_devices", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("device_id");
            table.string("caption").default("");
            table.string("device_type").default("mobile");
            table.timestamps();

            table.unique(["user_id", "device_id"]);
        })
        .await
}
