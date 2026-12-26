use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("push_preferences", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.boolean("subscribed_shows").default(true);
            table.boolean("followed_hosts").default(true);
            table.timestamps();

            table.unique(["user_id"]);
        })
        .await?;

    tx.schema()
        .create("push_notifications", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.big_integer("episode_id").nullable();
            table.big_integer("podcast_id").nullable();
            table.string("kind").default("new_episode");
            table.string("title");
            table.text("body");
            table.text("url");
            table.integer("delivered").default(0);
            table.integer("failed").default(0);
            table.timestamps();

            table.index(["user_id", "created_at"]);
        })
        .await
}
