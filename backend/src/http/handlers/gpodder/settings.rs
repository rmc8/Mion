use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::models::GpodderSetting;
use crate::support::api_error::ApiError;

use super::auth::{authenticate_gpodder, unauthorized};
use super::devices::ensure_device;
use super::{
    ScopeQuery, normalize_device, parse_body, read_body, resolve_accessible_episode, resolve_accessible_podcast,
    strip_json_suffix,
};

#[derive(Debug, Deserialize, Default)]
struct SettingsUpdatePayload {
    #[serde(default)]
    set: Option<Map<String, Value>>,
    #[serde(default)]
    remove: Option<Vec<String>>,
}

async fn resolve_scope_key(
    user_id: u64,
    raw_scope: &str,
    query: &ScopeQuery,
) -> laravel::Result<Result<String, ApiError>> {
    let scope = strip_json_suffix(raw_scope.trim());
    let required = |value: &Option<String>| -> Option<String> {
        value
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(ToOwned::to_owned)
    };
    let key = match scope {
        "account" => String::new(),
        "device" => {
            let Some(device) = required(&query.device) else {
                return Ok(Err(ApiError::bad_request("Query parameter 'device' is required.")));
            };
            let device = ensure_device(user_id, &normalize_device(&device)).await?;
            device.device_id
        }
        "podcast" => {
            let Some(podcast_url) = required(&query.podcast) else {
                return Ok(Err(ApiError::bad_request("Query parameter 'podcast' is required.")));
            };
            let Some(podcast) = resolve_accessible_podcast(user_id, &podcast_url).await? else {
                return Ok(Err(ApiError::not_found("Podcast not found.")));
            };
            podcast.rss_url
        }
        "episode" => {
            let Some(podcast_url) = required(&query.podcast) else {
                return Ok(Err(ApiError::bad_request("Query parameter 'podcast' is required.")));
            };
            let Some(episode_url) = required(&query.episode) else {
                return Ok(Err(ApiError::bad_request("Query parameter 'episode' is required.")));
            };
            let Some((podcast, episode)) = resolve_accessible_episode(user_id, &podcast_url, &episode_url).await?
            else {
                return Ok(Err(ApiError::not_found("Episode not found.")));
            };
            format!("{}\u{1f}{}", podcast.rss_url, episode.audio_url)
        }
        _ => return Ok(Err(ApiError::bad_request("Unknown settings scope."))),
    };
    Ok(Ok(format!("{scope}\u{1e}{key}")))
}

fn settings_object(raw: Option<&str>) -> Map<String, Value> {
    raw.and_then(|value| serde_json::from_str::<Value>(value).ok())
        .and_then(|value| match value {
            Value::Object(map) => Some(map),
            _ => None,
        })
        .unwrap_or_default()
}

/// `GET /api/2/settings/{username}/{scope}.json[?device=|?podcast=[&episode=]]`
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn get_settings(
    Params((_username, scope)): Params<(String, String)>,
    Query(query): Query<ScopeQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    let key = match resolve_scope_key(user.id, &scope, &query).await? {
        Ok(key) => key,
        Err(error) => return Ok(error.into_response()),
    };
    let existing =
        GpodderSetting::first_where(GpodderSetting::user_id.eq(user.id) & GpodderSetting::scope_key.eq(&key)).await?;
    let object = settings_object(existing.as_ref().map(|setting| setting.settings_json.as_str()));
    Ok(Json(Value::Object(object)).into_response())
}

/// `POST /api/2/settings/{username}/{scope}.json[?device=|?podcast=[&episode=]]`
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn post_settings(
    Params((_username, scope)): Params<(String, String)>,
    Query(query): Query<ScopeQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    let key = match resolve_scope_key(user.id, &scope, &query).await? {
        Ok(key) => key,
        Err(error) => return Ok(error.into_response()),
    };
    let Ok(bytes) = read_body(request).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let payload = match parse_body::<SettingsUpdatePayload>(&bytes) {
        Ok(payload) => payload,
        Err(response) => return Ok(response),
    };

    let set = payload.set;
    let remove = payload.remove;
    let user_id = user.id;
    let value = db::transaction(async |_| {
        let existing =
            GpodderSetting::first_where(GpodderSetting::user_id.eq(user_id) & GpodderSetting::scope_key.eq(&key))
                .await?;
        let mut object = settings_object(existing.as_ref().map(|setting| setting.settings_json.as_str()));
        if let Some(set) = set {
            for (name, value) in set {
                object.insert(name, value);
            }
        }
        if let Some(remove) = remove {
            for name in remove {
                object.remove(&name);
            }
        }
        let value = Value::Object(object);
        let encoded = value.to_string();

        match existing {
            Some(mut setting) => {
                update!(setting { settings_json: encoded }).await?;
            }
            None => {
                create!(GpodderSetting {
                    user_id,
                    scope: strip_json_suffix(scope.trim()).to_string(),
                    scope_key: key,
                    settings_json: encoded,
                })
                .await?;
            }
        }
        Ok(value)
    })
    .await?;

    Ok(Json(value).into_response())
}
