use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("gpodder_devices", |table| {
            table.timestamp("last_sync_at").nullable();
        })
        .await?;

    tx.schema()
        .create("gpodder_settings", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("scope");
            table.string("scope_key").default("");
            table.text("settings_json");
            table.timestamps();

            table.unique(["user_id", "scope", "scope_key"]);
        })
        .await?;

    tx.schema()
        .create("gpodder_episode_actions", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.text("podcast_url");
            table.text("episode_url");
            table.string("action");
            table.big_integer("position").nullable();
            table.big_integer("total").nullable();
            table.big_integer("started").nullable();
            table.timestamp("acted_at").nullable();
            table.timestamps();

            table.index(["user_id", "action"]);
            table.index(["user_id", "acted_at"]);
        })
        .await?;

    tx.schema()
        .create("gpodder_lists", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("title");
            table.string("slug");
            table.timestamps();

            table.unique(["user_id", "slug"]);
        })
        .await?;

    tx.schema()
        .create("gpodder_list_items", |table| {
            table.id();
            table
                .foreign_id("list_id")
                .references("gpodder_lists")
                .cascade_on_delete();
            table.text("podcast_url");
            table.string("title").default("");
            table.string("author").nullable();
            table.timestamps();

            table.index(["list_id"]);
        })
        .await?;

    tx.schema()
        .create("gpodder_chapters", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.text("podcast_url");
            table.text("episode_url");
            table.big_integer("start_seconds");
            table.big_integer("end_seconds");
            table.string("label").default("");
            table.boolean("advertisement").default(false);
            table.timestamps();

            table.unique(["user_id", "podcast_url", "episode_url", "start_seconds", "end_seconds"]);
        })
        .await?;

    tx.schema()
        .create("progress_update_receipts", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("update_id");
            table.text("result_json").nullable();
            table.timestamps();

            table.unique(["user_id", "update_id"]);
            table.index(["user_id", "created_at"]);
        })
        .await
}
