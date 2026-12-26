mod delivery;
mod preferences;
mod recipients;

use std::collections::{HashMap, HashSet};

use serde_json::json;

use crate::config::mion::Mion;
use crate::models::{Episode, Podcast, PushSubscription};

use delivery::deliver;
use recipients::{follower_recipients, notified_episode_recipients, preferences_for_users, subscription_recipients};

pub use delivery::ensure_vapid_key;
pub use preferences::{NotificationRecord, PushPreferences, load_preferences, record_notification};

fn new_episode_payload(podcast_title: &str, body: &str, episode_id: u64) -> serde_json::Value {
    json!({
        "title": podcast_title,
        "body": body,
        "url": format!("episodes/{episode_id}?play=1"),
        "episode_id": episode_id,
    })
}

/// Sends Web Push notifications for newly discovered episodes to subscribers and followers.
///
/// Recipients can opt out of subscribed-show notifications or followed-host notifications via
/// their push preferences. Already-notified episodes are skipped per user to prevent duplicates,
/// and each user's delivery attempt is recorded in their notification history.
pub async fn notify_new_episodes(mion: &Mion, podcast: &Podcast, episode_ids: &[u64]) {
    if episode_ids.is_empty() {
        return;
    }
    let subscriber_ids = match subscription_recipients(podcast).await {
        Ok(ids) => ids,
        Err(err) => {
            tracing::warn!(error = %err, podcast_id = podcast.id, "Failed to resolve push subscribers");
            HashSet::new()
        }
    };
    let follower_ids = match follower_recipients(podcast).await {
        Ok(ids) => ids,
        Err(err) => {
            tracing::warn!(error = %err, podcast_id = podcast.id, "Failed to resolve push followers");
            HashSet::new()
        }
    };
    let mut candidates: HashSet<u64> = subscriber_ids.union(&follower_ids).copied().collect();
    if candidates.is_empty() {
        return;
    }
    let candidate_ids: Vec<u64> = candidates.iter().copied().collect();
    let prefs = preferences_for_users(&candidate_ids).await.unwrap_or_default();
    candidates.retain(|user_id| {
        let pref = prefs.get(user_id).copied().unwrap_or_default();
        let via_subscription = subscriber_ids.contains(user_id) && pref.subscribed_shows;
        let via_follower = follower_ids.contains(user_id) && pref.followed_hosts;
        via_subscription || via_follower
    });
    if candidates.is_empty() {
        return;
    }
    let candidate_ids: Vec<u64> = candidates.iter().copied().collect();
    let episode_id = episode_ids[0];
    let already_notified = notified_episode_recipients(episode_id, &candidate_ids)
        .await
        .unwrap_or_default();
    candidates.retain(|user_id| !already_notified.contains(user_id));
    if candidates.is_empty() {
        return;
    }
    let mut recipient_ids: Vec<u64> = candidates.into_iter().collect();
    recipient_ids.sort_unstable();

    let subscriptions = match PushSubscription::query()
        .filter(PushSubscription::user_id.is_in(recipient_ids.clone()))
        .get()
        .await
    {
        Ok(subscriptions) => subscriptions,
        Err(err) => {
            tracing::warn!(error = %err, podcast_id = podcast.id, "Failed to load push subscriptions");
            return;
        }
    };
    if subscriptions.is_empty() {
        return;
    }
    let mut by_user: HashMap<u64, Vec<PushSubscription>> = HashMap::new();
    for subscription in subscriptions {
        by_user.entry(subscription.user_id).or_default().push(subscription);
    }

    let url = format!("episodes/{episode_id}?play=1");
    let body = match (episode_ids.len(), Episode::find(episode_id).await) {
        (1, Ok(Some(episode))) => format!("New episode: {}", episode.title),
        (count, _) => format!("{count} new episodes"),
    };
    let payload = new_episode_payload(&podcast.title, &body, episode_id);

    let mut total_sent = 0;
    let mut total_failed = 0;
    for user_id in recipient_ids {
        let Some(user_subscriptions) = by_user.get(&user_id) else {
            continue;
        };
        let (sent, failed) = deliver(mion, user_subscriptions, &payload).await;
        total_sent += sent;
        total_failed += failed;
        record_notification(NotificationRecord {
            user_id,
            episode_id: Some(episode_id),
            podcast_id: Some(podcast.id),
            kind: "new_episode",
            title: &podcast.title,
            body: &body,
            url: &url,
            sent,
            failed,
        })
        .await;
    }
    tracing::info!(
        podcast_id = podcast.id,
        sent = total_sent,
        failed = total_failed,
        "Push notifications delivered"
    );
}

/// Sends a test notification to every subscription owned by the user.
pub async fn send_test(mion: &Mion, user_id: u64) -> (usize, usize) {
    let Ok(subscriptions) = PushSubscription::query()
        .filter(PushSubscription::user_id.eq(user_id))
        .get()
        .await
    else {
        return (0, 0);
    };
    let payload = json!({
        "title": "Mion",
        "body": "Test notification",
        "url": "",
    });
    deliver(mion, &subscriptions, &payload).await
}

#[cfg(test)]
mod tests {
    use super::new_episode_payload;

    #[test]
    fn new_episode_payload_links_directly_to_the_player() {
        let payload = new_episode_payload("Push Show", "New episode: First", 42);
        assert_eq!(payload["title"], "Push Show");
        assert_eq!(payload["body"], "New episode: First");
        assert_eq!(payload["url"], "episodes/42?play=1");
        assert_eq!(payload["episode_id"], 42);
    }
}
