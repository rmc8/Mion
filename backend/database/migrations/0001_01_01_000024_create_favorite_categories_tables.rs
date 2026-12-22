use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("favorite_categories", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.timestamps();

            table.unique(["user_id", "name"]);
        })
        .await?;

    tx.schema()
        .create("favorite_category_items", |table| {
            table.id();
            table
                .foreign_id("category_id")
                .references("favorite_categories")
                .cascade_on_delete();
            table.string("item_type");
            table.big_integer("item_id");
            table.timestamps();

            table.unique(["category_id", "item_type", "item_id"]);
            table.index(["item_type", "item_id"]);
        })
        .await
}
