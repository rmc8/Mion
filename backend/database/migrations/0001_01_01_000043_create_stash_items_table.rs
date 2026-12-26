use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("stash_items", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.text("url");
            table.string("title");
            table.string("status").default("pending");
            table.text("error").nullable();
            table.string("local_path").nullable();
            table.big_integer("file_size_bytes").default(0);
            table.string("mime_type").nullable();
            table.timestamps();

            table.index(["user_id", "created_at"]);
        })
        .await
}
