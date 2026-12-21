use laravel::db::{Driver, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    if tx.driver() != Driver::Postgres {
        return Ok(());
    }

    // Substring search across languages (including CJK) needs trigram matching rather than
    // whitespace-based `simple` full-text search, which treats a Japanese phrase as one token.
    tx.query("CREATE EXTENSION IF NOT EXISTS pg_trgm").statement().await?;
    tx.query("DROP INDEX IF EXISTS episode_transcripts_content_fts_idx")
        .statement()
        .await?;
    tx.query(
        "CREATE INDEX IF NOT EXISTS episode_transcripts_content_trgm_idx \
         ON episode_transcripts USING GIN (content gin_trgm_ops)",
    )
    .statement()
    .await?;
    Ok(())
}
