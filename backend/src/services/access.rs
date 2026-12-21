use crate::models::{Episode, Podcast, Subscription};

/// Returns podcast IDs a user may access: their active subscriptions plus shared library shows.
pub(crate) async fn accessible_podcast_ids(user_id: u64) -> laravel::Result<Vec<u64>> {
    let subs = Subscription::query()
        .filter(Subscription::user_id.eq(user_id) & Subscription::deleted_at.is_null())
        .get()
        .await?;
    let mut ids: Vec<u64> = subs.into_iter().map(|sub| sub.podcast_id).collect();
    let shared = Podcast::query().filter(Podcast::is_shared.eq(true)).get().await?;
    for podcast in shared {
        if !ids.contains(&podcast.id) {
            ids.push(podcast.id);
        }
    }
    Ok(ids)
}

pub(crate) async fn is_subscribed(user_id: u64, podcast_id: u64) -> laravel::Result<bool> {
    Ok(Subscription::first_where(
        Subscription::user_id.eq(user_id)
            & Subscription::podcast_id.eq(podcast_id)
            & Subscription::deleted_at.is_null(),
    )
    .await?
    .is_some())
}

pub(crate) async fn can_access_podcast(user_id: u64, podcast_id: u64) -> laravel::Result<bool> {
    if is_subscribed(user_id, podcast_id).await? {
        return Ok(true);
    }
    Ok(
        Podcast::first_where(Podcast::id.eq(podcast_id) & Podcast::is_shared.eq(true))
            .await?
            .is_some(),
    )
}

pub(crate) async fn accessible_episode(user_id: u64, episode_id: u64) -> laravel::Result<Option<Episode>> {
    let Some(episode) = Episode::find(episode_id).await? else {
        return Ok(None);
    };
    if can_access_podcast(user_id, episode.podcast_id).await? {
        Ok(Some(episode))
    } else {
        Ok(None)
    }
}
