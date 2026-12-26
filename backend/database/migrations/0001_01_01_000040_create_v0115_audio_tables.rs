use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("podcasts", |table| {
            table.string("processing_mode").default("pass_through");
            table.boolean("processed_feed_only").default(false);
            table.boolean("skip_segments_enabled").default(true);
        })
        .await?;

    tx.schema()
        .alter("episodes", |table| {
            table.timestamp("processed_at").nullable();
        })
        .await?;

    tx.schema()
        .create("download_events", |table| {
            table.id();
            table.foreign_id("episode_id").constrained().cascade_on_delete();
            table.foreign_id("podcast_id").constrained().cascade_on_delete();
            table.big_integer("user_id").nullable();
            table.string("client").default("api");
            table.text("feed_key").nullable();
            table.string("status").default("completed");
            table.big_integer("bytes").default(0);
            table.text("error_message").nullable();
            table.timestamps();

            table.index(["podcast_id", "created_at"]);
            table.index(["episode_id"]);
            table.index(["client"]);
        })
        .await?;

    tx.schema()
        .create("episode_skip_segments", |table| {
            table.id();
            table.foreign_id("episode_id").constrained().cascade_on_delete();
            table.double("start_time").default(0.0);
            table.double("end_time").default(0.0);
            table.string("category").default("ad");
            table.string("title").default("");
            table.string("source").default("detected");
            table.double("confidence").nullable();
            table.timestamp("disabled_at").nullable();
            table.timestamps();

            table.index(["episode_id", "start_time"]);
        })
        .await?;

    tx.schema()
        .create("skip_segment_reports", |table| {
            table.id();
            table
                .foreign_id("segment_id")
                .references("episode_skip_segments")
                .cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.timestamps();

            table.unique(["segment_id", "user_id"]);
        })
        .await
}
