use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("podcasts", |table| {
            table.id();
            table.string("rss_url").unique();
            table.string("title");
            table.string("author").nullable();
            table.text("description").nullable();
            table.text("description_plain").nullable();
            table.text("categories").nullable();
            table.string("website_url").nullable();
            table.string("image_url").nullable();
            table.string("cached_image_path").nullable();
            table.string("language").nullable();
            table.boolean("explicit").default(false);
            table.string("moved_to_url").nullable();
            table.string("etag").nullable();
            table.string("last_modified").nullable();
            table.timestamp("last_fetched_at").nullable();
            table.timestamp("next_fetch_at").nullable();
            table.integer("consecutive_failures").default(0);
            table.text("last_error").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("episodes", |table| {
            table.id();
            table.foreign_id("podcast_id").constrained().cascade_on_delete();
            table.string("guid");
            table.string("title");
            table.text("description").nullable();
            table.text("description_plain").nullable();
            table.string("audio_url");
            table.string("media_type").nullable();
            table.big_integer("file_size_bytes").nullable();
            table.integer("duration_seconds").nullable();
            table.integer("episode_number").nullable();
            table.integer("season_number").nullable();
            table.string("image_url").nullable();
            table.string("chapters_url").nullable();
            table.string("chapters_type").nullable();
            table.timestamp("published_at").nullable();
            table.timestamps();

            table.unique(["podcast_id", "guid"]);
            table.index(["podcast_id", "published_at"]);
        })
        .await?;

    tx.schema()
        .create("episode_files", |table| {
            table.id();
            table
                .foreign_id("episode_id")
                .unique()
                .constrained()
                .cascade_on_delete();
            table.string("local_path");
            table.big_integer("file_size_bytes");
            table.string("mime_type").nullable();
            table.string("etag").nullable();
            table.timestamp("downloaded_at");
            table.timestamp("deleted_at").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("subscriptions", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("podcast_id").constrained().cascade_on_delete();
            table.timestamp("deleted_at").nullable();
            table.timestamps();

            table.unique(["user_id", "podcast_id"]);
            table.index(["user_id", "deleted_at"]);
        })
        .await?;

    tx.schema()
        .create("podcast_settings", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("podcast_id").constrained().cascade_on_delete();
            table.boolean("auto_download").default(false);
            table.string("auto_queue_mode").default("none");
            table.integer("auto_cleanup_days").nullable();
            table.integer("keep_latest").nullable();
            table.integer("min_duration_seconds").nullable();
            table.integer("max_duration_seconds").nullable();
            table.double("playback_speed").default(1.0);
            table.integer("skip_intro_seconds").default(0);
            table.integer("skip_outro_seconds").default(0);
            table.integer("resume_rewind_seconds").default(3);
            table.timestamps();

            table.unique(["user_id", "podcast_id"]);
        })
        .await
}
