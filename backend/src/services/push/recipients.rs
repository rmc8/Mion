use std::collections::{HashMap, HashSet};

use crate::http::handlers::person_follows::podcast_person_keys;
use crate::models::{PersonFollow, Podcast, PushNotification, PushPreference, Subscription};

use super::preferences::PushPreferences;

pub(super) async fn subscription_recipients(podcast: &Podcast) -> laravel::Result<HashSet<u64>> {
    Ok(Subscription::query()
        .filter(Subscription::podcast_id.eq(podcast.id) & Subscription::deleted_at.is_null())
        .get()
        .await?
        .into_iter()
        .map(|subscription| subscription.user_id)
        .collect())
}

pub(super) async fn follower_recipients(podcast: &Podcast) -> laravel::Result<HashSet<u64>> {
    let keys: Vec<String> = podcast_person_keys(podcast).into_iter().collect();
    if keys.is_empty() {
        return Ok(HashSet::new());
    }
    Ok(PersonFollow::query()
        .filter(PersonFollow::person_key.is_in(keys))
        .get()
        .await?
        .into_iter()
        .map(|follow| follow.user_id)
        .collect())
}

pub(super) async fn preferences_for_users(user_ids: &[u64]) -> laravel::Result<HashMap<u64, PushPreferences>> {
    if user_ids.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(PushPreference::query()
        .filter(PushPreference::user_id.is_in(user_ids.to_vec()))
        .get()
        .await?
        .into_iter()
        .map(|prefs| {
            (
                prefs.user_id,
                PushPreferences {
                    subscribed_shows: prefs.subscribed_shows,
                    followed_hosts: prefs.followed_hosts,
                },
            )
        })
        .collect())
}

pub(super) async fn notified_episode_recipients(episode_id: u64, user_ids: &[u64]) -> laravel::Result<HashSet<u64>> {
    if user_ids.is_empty() {
        return Ok(HashSet::new());
    }
    let entries = PushNotification::query()
        .filter(PushNotification::user_id.is_in(user_ids.to_vec()) & PushNotification::kind.eq("new_episode"))
        .get()
        .await?;
    Ok(entries
        .into_iter()
        .filter(|entry| entry.episode_id == Some(episode_id))
        .map(|entry| entry.user_id)
        .collect())
}
