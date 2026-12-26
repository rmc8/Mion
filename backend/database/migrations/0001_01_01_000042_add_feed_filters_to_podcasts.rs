use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("podcasts", |table| {
            table.text("include_title_regex").nullable();
            table.text("include_description_regex").nullable();
            table.integer("min_age_days").nullable();
            table.integer("max_age_days").nullable();
        })
        .await
}
