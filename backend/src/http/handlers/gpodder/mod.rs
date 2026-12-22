mod auth;
mod devices;
mod sync;

use laravel::prelude::*;

use crate::support::api_error::ApiError;

pub use auth::{login, logout};
pub use devices::{get_devices, patch_device, post_device};
pub use sync::{get_episode_actions, get_subscriptions, post_episode_actions, post_subscriptions};

pub(super) const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

#[laravel::query]
pub struct EpisodeActionsQuery {
    pub since: Option<i64>,
    pub podcast: Option<String>,
    pub episode: Option<String>,
}

#[laravel::query]
pub struct SubscriptionsQuery {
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
