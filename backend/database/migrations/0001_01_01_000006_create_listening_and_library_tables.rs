use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("playback_positions", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("episode_id").constrained().cascade_on_delete();
            table.integer("position_seconds").default(0);
            table.integer("duration_seconds").nullable();
            table.boolean("completed").default(false);
            table.timestamp("observed_at");
            table.timestamps();

            table.unique(["user_id", "episode_id"]);
        })
        .await?;

    tx.schema()
        .create("listening_events", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("episode_id").constrained().cascade_on_delete();
            table.foreign_id("podcast_id").constrained().cascade_on_delete();
            table.string("media_kind").default("podcast");
            table.string("client").default("web");
            table.integer("delta_seconds");
            table.integer("speed_saved_seconds").default(0);
            table.integer("skip_saved_seconds").default(0);
            table.integer("start_position").default(0);
            table.integer("end_position").default(0);
            table.timestamp("listened_at");
            table.timestamps();

            table.index(["user_id", "listened_at"]);
            table.index(["user_id", "podcast_id"]);
        })
        .await?;

    tx.schema()
        .create("queue_items", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("episode_id").constrained().cascade_on_delete();
            table.integer("position");
            table.timestamp("added_at");
            table.timestamps();

            table.unique(["user_id", "episode_id"]);
            table.index(["user_id", "position"]);
        })
        .await?;

    tx.schema()
        .create("playlists", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.text("description").nullable();
            table.timestamps();

            table.index(["user_id"]);
        })
        .await?;

    tx.schema()
        .create("playlist_items", |table| {
            table.id();
            table.foreign_id("playlist_id").constrained().cascade_on_delete();
            table.foreign_id("episode_id").constrained().cascade_on_delete();
            table.integer("position");
            table.timestamps();

            table.unique(["playlist_id", "episode_id"]);
            table.index(["playlist_id", "position"]);
        })
        .await
}
