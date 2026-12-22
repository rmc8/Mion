use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("person_follows", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("person_key");
            table.string("name");
            table.text("role").nullable();
            table.text("group_name").nullable();
            table.text("href").nullable();
            table.text("img").nullable();
            table.timestamps();

            table.unique(["user_id", "person_key"]);
            table.index(["user_id"]);
        })
        .await
}
