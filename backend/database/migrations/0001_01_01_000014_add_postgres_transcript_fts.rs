use laravel::db::{Driver, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if tx.driver() != Driver::Postgres {
        return Ok(());
    }

    tx.query(
        "CREATE INDEX IF NOT EXISTS episode_transcripts_content_fts_idx \
         ON episode_transcripts USING GIN (to_tsvector('simple', content))",
    )
    .statement()
    .await?;
    Ok(())
}
