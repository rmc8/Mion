use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("push_subscriptions", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.text("endpoint").unique();
            table.string("p256dh");
            table.string("auth");
            table.timestamps();

            table.index(["user_id"]);
        })
        .await
}
