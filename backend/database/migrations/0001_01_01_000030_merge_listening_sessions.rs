use laravel::db::{self, FromRow, Transaction};
use laravel::time::Timestamp;

use crate::models::SESSION_GAP_SECS;

#[derive(FromRow)]
struct EventRow {
    id: u64,
    user_id: u64,
    episode_id: u64,
    delta_seconds: i64,
    speed_saved_seconds: i64,
    skip_saved_seconds: i64,
    end_position: i64,
    listened_at: Timestamp,
}

struct SessionRow {
    id: u64,
    user_id: u64,
    episode_id: u64,
    delta_seconds: i64,
    speed_saved_seconds: i64,
    skip_saved_seconds: i64,
    end_position: i64,
    listened_at: Timestamp,
    merged: bool,
}

/// Merge legacy per-flush progress rows into contiguous listening sessions.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let rows: Vec<EventRow> = tx
        .query(
            "SELECT id, user_id, episode_id, delta_seconds, speed_saved_seconds, \
                    skip_saved_seconds, end_position, listened_at \
             FROM listening_events \
             ORDER BY user_id, episode_id, listened_at, id",
        )
        .select_as()
        .await?;

    let mut sessions: Vec<SessionRow> = Vec::new();
    let mut delete_ids: Vec<u64> = Vec::new();

    for row in rows {
        if let Some(current) = sessions.last_mut() {
            let gap = row.listened_at.as_second() - current.listened_at.as_second();
            if current.user_id == row.user_id
                && current.episode_id == row.episode_id
                && (0..=SESSION_GAP_SECS).contains(&gap)
            {
                current.delta_seconds = current.delta_seconds.saturating_add(row.delta_seconds);
                current.speed_saved_seconds = current.speed_saved_seconds.saturating_add(row.speed_saved_seconds);
                current.skip_saved_seconds = current.skip_saved_seconds.saturating_add(row.skip_saved_seconds);
                current.end_position = row.end_position;
                current.listened_at = row.listened_at;
                current.merged = true;
                delete_ids.push(row.id);
                continue;
            }
        }
        sessions.push(SessionRow {
            id: row.id,
            user_id: row.user_id,
            episode_id: row.episode_id,
            delta_seconds: row.delta_seconds,
            speed_saved_seconds: row.speed_saved_seconds,
            skip_saved_seconds: row.skip_saved_seconds,
            end_position: row.end_position,
            listened_at: row.listened_at,
            merged: false,
        });
    }

    for session in sessions.into_iter().filter(|session| session.merged) {
        let SessionRow {
            id,
            delta_seconds,
            speed_saved_seconds,
            skip_saved_seconds,
            end_position,
            listened_at,
            ..
        } = session;
        db::query!(
            tx,
            "UPDATE listening_events \
             SET delta_seconds = {delta_seconds}, \
                 speed_saved_seconds = {speed_saved_seconds}, \
                 skip_saved_seconds = {skip_saved_seconds}, \
                 end_position = {end_position}, \
                 listened_at = {listened_at} \
             WHERE id = {id}"
        )
        .update()
        .await?;
    }

    for id in delete_ids {
        db::query!(tx, "DELETE FROM listening_events WHERE id = {id}")
            .update()
            .await?;
    }

    Ok(())
}
