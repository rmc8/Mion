use std::collections::HashSet;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rand::Rng as _;
use serde_json::json;
use web_push::{ContentEncoding, SubscriptionInfo, VapidSignatureBuilder, WebPushMessageBuilder};

use crate::config::mion::Mion;
use crate::http::handlers::person_follows::podcast_person_keys;
use crate::http::handlers::server_settings::{load_settings, save_settings};
use crate::models::{Episode, PersonFollow, Podcast, PushSubscription, Subscription};

const VAPID_SUBJECT: &str = "mailto:admin@localhost";
const DEFAULT_TTL_SECS: u32 = 24 * 60 * 60;

fn key_pair_from_private(private_b64: &str) -> Option<(String, String)> {
    let trimmed = private_b64.trim();
    if trimmed.is_empty() {
        return None;
    }
    let builder = VapidSignatureBuilder::from_base64_no_sub(trimmed).ok()?;
    let public = URL_SAFE_NO_PAD.encode(builder.get_public_key());
    Some((trimmed.to_string(), public))
}

/// Returns the persisted VAPID key pair, generating and saving one on first use.
///
/// # Errors
///
/// Returns a message when the key cannot be generated or persisted.
pub async fn ensure_vapid_key(mion: &Mion) -> Result<(String, String), String> {
    let mut settings = load_settings(mion).await;
    if let Some(pair) = key_pair_from_private(&settings.vapid_private_key) {
        return Ok(pair);
    }
    let mut private = String::new();
    for _ in 0..16 {
        let mut bytes = [0u8; 32];
        rand::rng().fill_bytes(&mut bytes);
        let candidate = URL_SAFE_NO_PAD.encode(bytes);
        if key_pair_from_private(&candidate).is_some() {
            private = candidate;
            break;
        }
    }
    if private.is_empty() {
        return Err("Failed to generate a VAPID key".to_string());
    }
    let pair = key_pair_from_private(&private).ok_or_else(|| "Failed to derive VAPID public key".to_string())?;
    settings.vapid_private_key = private;
    save_settings(mion, &settings).await.map_err(|e| e.to_string())?;
    Ok(pair)
}

async fn recipient_ids(podcast: &Podcast) -> laravel::Result<Vec<u64>> {
    let mut ids: HashSet<u64> = Subscription::query()
        .filter(Subscription::podcast_id.eq(podcast.id) & Subscription::deleted_at.is_null())
        .get()
        .await?
        .into_iter()
        .map(|subscription| subscription.user_id)
        .collect();
    let keys: Vec<String> = podcast_person_keys(podcast).into_iter().collect();
    if !keys.is_empty() {
        let follows = PersonFollow::query()
            .filter(PersonFollow::person_key.is_in(keys))
            .get()
            .await?;
        for follow in follows {
            ids.insert(follow.user_id);
        }
    }
    Ok(ids.into_iter().collect())
}

async fn send_to_subscription(
    client: &reqwest::Client,
    private_key: &str,
    subscription: &PushSubscription,
    payload: &serde_json::Value,
) -> Result<(), String> {
    let info = SubscriptionInfo::new(
        subscription.endpoint.clone(),
        subscription.p256dh.clone(),
        subscription.auth.clone(),
    );
    let mut signature_builder =
        VapidSignatureBuilder::from_base64(private_key, &info).map_err(|err| err.to_string())?;
    signature_builder.add_claim("sub", VAPID_SUBJECT);
    let signature = signature_builder.build().map_err(|err| err.to_string())?;

    let body = serde_json::to_vec(payload).map_err(|err| err.to_string())?;
    let mut builder = WebPushMessageBuilder::new(&info);
    builder.set_ttl(DEFAULT_TTL_SECS);
    builder.set_payload(ContentEncoding::Aes128Gcm, &body);
    builder.set_vapid_signature(signature);
    let message = builder.build().map_err(|err| err.to_string())?;
    let payload = message
        .payload
        .ok_or_else(|| "Missing encrypted push payload".to_string())?;

    let endpoint = message.endpoint.to_string();
    let mut request = client
        .post(&endpoint)
        .header("TTL", message.ttl.to_string())
        .header("Content-Encoding", payload.content_encoding.to_str())
        .header("Content-Type", "application/octet-stream")
        .body(payload.content);
    for (name, value) in &payload.crypto_headers {
        request = request.header(*name, value);
    }
    let response = request.send().await.map_err(|err| err.to_string())?;
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    if matches!(status.as_u16(), 404 | 410)
        && let Ok(Some(found)) = PushSubscription::find(subscription.id).await
    {
        let _ = found.delete().await;
    }
    Err(format!("Push endpoint returned {status}"))
}

async fn deliver(mion: &Mion, subscriptions: &[PushSubscription], payload: &serde_json::Value) -> (usize, usize) {
    if subscriptions.is_empty() {
        return (0, 0);
    }
    let (private_key, _) = match ensure_vapid_key(mion).await {
        Ok(pair) => pair,
        Err(err) => {
            tracing::warn!(error = %err, "Skipping push notifications: VAPID key unavailable");
            return (0, subscriptions.len());
        }
    };
    let client = match reqwest::Client::builder().timeout(Duration::from_secs(10)).build() {
        Ok(client) => client,
        Err(err) => {
            tracing::warn!(error = %err, "Skipping push notifications: HTTP client unavailable");
            return (0, subscriptions.len());
        }
    };
    let mut sent = 0;
    let mut failed = 0;
    for subscription in subscriptions {
        match send_to_subscription(&client, &private_key, subscription, payload).await {
            Ok(()) => sent += 1,
            Err(err) => {
                failed += 1;
                tracing::debug!(error = %err, subscription_id = subscription.id, "Push delivery failed");
            }
        }
    }
    (sent, failed)
}

/// Sends Web Push notifications for newly discovered episodes to subscribers and followers.
pub async fn notify_new_episodes(mion: &Mion, podcast: &Podcast, episode_ids: &[u64]) {
    if episode_ids.is_empty() {
        return;
    }
    let Ok(recipients) = recipient_ids(podcast).await else {
        tracing::warn!(
            podcast_id = podcast.id,
            "Failed to resolve push notification recipients"
        );
        return;
    };
    if recipients.is_empty() {
        return;
    }
    let Ok(subscriptions) = PushSubscription::query()
        .filter(PushSubscription::user_id.is_in(recipients))
        .get()
        .await
    else {
        tracing::warn!(podcast_id = podcast.id, "Failed to load push subscriptions");
        return;
    };
    let body = match (episode_ids.len(), Episode::find(episode_ids[0]).await) {
        (1, Ok(Some(episode))) => format!("New episode: {}", episode.title),
        (count, _) => format!("{count} new episodes"),
    };
    let payload = json!({
        "title": podcast.title,
        "body": body,
        "url": format!("episodes/{}", episode_ids[0]),
    });
    let (sent, failed) = deliver(mion, &subscriptions, &payload).await;
    tracing::info!(podcast_id = podcast.id, sent, failed, "Push notifications delivered");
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
