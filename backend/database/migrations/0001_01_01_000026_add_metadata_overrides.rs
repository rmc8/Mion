use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("podcasts", |table| {
            table.boolean("title_overridden").default(false);
        })
        .await?;
    tx.schema()
        .alter("podcasts", |table| {
            table.boolean("author_overridden").default(false);
        })
        .await?;
    tx.schema()
        .alter("podcasts", |table| {
            table.boolean("description_overridden").default(false);
        })
        .await?;
    tx.schema()
        .alter("podcasts", |table| {
            table.boolean("image_url_overridden").default(false);
        })
        .await?;
    tx.schema()
        .alter("episodes", |table| {
            table.text("custom_chapters").nullable();
        })
        .await
}
