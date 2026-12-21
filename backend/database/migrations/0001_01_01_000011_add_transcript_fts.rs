use laravel::db::{Driver, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // SQLite FTS5 trigram index for substring search across CJK and Latin text.
    // PostgreSQL keeps the LIKE fallback; full-text there is a separate follow-up.
    if tx.driver() != Driver::Sqlite {
        return Ok(());
    }

    for statement in [
        "CREATE VIRTUAL TABLE episode_transcripts_fts USING fts5(\
         content, content='episode_transcripts', content_rowid='id', tokenize='trigram')",
        "INSERT INTO episode_transcripts_fts(rowid, content) \
         SELECT id, content FROM episode_transcripts",
        "CREATE TRIGGER episode_transcripts_fts_ai AFTER INSERT ON episode_transcripts BEGIN \
         INSERT INTO episode_transcripts_fts(rowid, content) VALUES (new.id, new.content); END",
        "CREATE TRIGGER episode_transcripts_fts_ad AFTER DELETE ON episode_transcripts BEGIN \
         INSERT INTO episode_transcripts_fts(episode_transcripts_fts, rowid, content) \
         VALUES ('delete', old.id, old.content); END",
        "CREATE TRIGGER episode_transcripts_fts_au AFTER UPDATE ON episode_transcripts BEGIN \
         INSERT INTO episode_transcripts_fts(episode_transcripts_fts, rowid, content) \
         VALUES ('delete', old.id, old.content); \
         INSERT INTO episode_transcripts_fts(rowid, content) VALUES (new.id, new.content); END",
    ] {
        tx.query(statement).statement().await?;
    }

    Ok(())
}
