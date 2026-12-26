mod auth;
mod chapters;
mod devices;
mod favorites;
mod lists;
mod settings;
mod sync;
mod updates;

use laravel::prelude::*;

use crate::models::{Episode, Podcast};
use crate::support::api_error::ApiError;

pub use auth::{login, logout};
pub use chapters::{get_chapters, post_chapters};
pub use devices::{get_devices, patch_device, post_device};
pub use favorites::{delete_favorite, get_favorites, post_favorite};
pub use lists::{create_list, delete_list, get_list, get_lists, update_list};
pub use settings::{get_settings, post_settings};
pub use sync::{
    get_episode_actions, get_subscriptions, nextcloud_episode_action_change, nextcloud_episode_actions,
    nextcloud_subscription_change, nextcloud_subscriptions, post_episode_actions, post_subscriptions,
};
pub use updates::{get_updates, nextcloud_updates};

pub(super) const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
pub(super) const NEXTCLOUD_DEVICE: &str = "nextcloud";

pub(super) async fn resolve_accessible_podcast(user_id: u64, podcast_url: &str) -> laravel::Result<Option<Podcast>> {
    let Some(podcast) = Podcast::first_where(Podcast::rss_url.eq(podcast_url.trim())).await? else {
        return Ok(None);
    };
    if !crate::services::access::can_access_podcast(user_id, podcast.id).await? {
        return Ok(None);
    }
    Ok(Some(podcast))
}

pub(super) async fn resolve_accessible_episode(
    user_id: u64,
    podcast_url: &str,
    episode_url: &str,
) -> laravel::Result<Option<(Podcast, Episode)>> {
    let Some(podcast) = resolve_accessible_podcast(user_id, podcast_url).await? else {
        return Ok(None);
    };
    let Some(episode) =
        Episode::first_where(Episode::podcast_id.eq(podcast.id) & Episode::audio_url.eq(episode_url.trim())).await?
    else {
        return Ok(None);
    };
    Ok(Some((podcast, episode)))
}

#[laravel::query]
pub struct EpisodeActionsQuery {
    pub since: Option<i64>,
    pub podcast: Option<String>,
    pub episode: Option<String>,
    pub device: Option<String>,
    #[serde(default)]
    pub aggregated: bool,
}

#[laravel::query]
pub struct SubscriptionsQuery {
    pub since: Option<i64>,
}

#[laravel::query]
pub struct DeviceQuery {
    pub device: Option<String>,
}

#[laravel::query]
pub struct ScopeQuery {
    pub device: Option<String>,
    pub podcast: Option<String>,
    pub episode: Option<String>,
}

#[laravel::query]
pub struct SinceQuery {
    pub since: Option<i64>,
}

#[laravel::query]
pub struct ChapterQuery {
    pub podcast: Option<String>,
    pub episode: Option<String>,
    pub since: Option<i64>,
}

/// Clients such as AntennaPod append `.json` to path parameters (e.g. `/devices/user.json`).
pub(super) fn strip_json_suffix(raw: &str) -> &str {
    raw.strip_suffix(".json").unwrap_or(raw)
}

pub(super) fn normalize_device(raw: &str) -> String {
    strip_json_suffix(raw.trim()).to_string()
}

pub(super) fn parse_body<T: serde::de::DeserializeOwned + Default>(bytes: &[u8]) -> Result<T, Response> {
    if bytes.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(T::default());
    }
    serde_json::from_slice::<T>(bytes).map_err(|err| {
        tracing::debug!(error = %err, "invalid gPodder request JSON");
        ApiError::bad_request("Invalid request JSON.").into_response()
    })
}

pub(super) async fn read_body(request: Request) -> Result<Vec<u8>, Response> {
    axum::body::to_bytes(request.into_http().into_body(), MAX_BODY_BYTES)
        .await
        .map(|bytes| bytes.to_vec())
        .map_err(|_| ApiError::bad_request("Request body too large.").into_response())
}

/// Cursor returned to sync clients; taken before queries so slow writes are not skipped.
pub(super) fn sync_cursor() -> i64 {
    chrono::Utc::now().timestamp()
}

#[cfg(test)]
mod tests {
    use super::auth::decode_base64;
    use super::{normalize_device, strip_json_suffix};

    #[test]
    fn decode_base64_decodes_basic_auth_pair() {
        assert_eq!(decode_base64("dXNlcjpwYXNz").as_deref(), Some(&b"user:pass"[..]));
        assert_eq!(decode_base64("YTpi").as_deref(), Some(&b"a:b"[..]));
        assert!(decode_base64("invalid!").is_none());
    }

    #[test]
    fn strip_json_suffix_handles_gpodder_path_params() {
        assert_eq!(strip_json_suffix("phone.json"), "phone");
        assert_eq!(strip_json_suffix("phone"), "phone");
        assert_eq!(normalize_device(" my-device.json "), "my-device");
    }
}
