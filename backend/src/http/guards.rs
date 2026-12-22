use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::model::update;
use laravel::prelude::*;

use crate::models::{ApiKey, User};
use crate::support::auth::hash_token;

const API_KEY_HEADER: &str = "x-api-key";
const AUTH_COOKIE: &str = "mion_auth";

#[singleton]
pub struct ApiKeyGuard;

fn cookie_api_key(request: &Request) -> Option<&str> {
    let header = request.header("cookie")?;
    header.split(';').find_map(|part| {
        let (name, value) = part.trim().split_once('=')?;
        (name == AUTH_COOKIE && !value.is_empty()).then_some(value)
    })
}

async fn user_for_key(raw_key: &str) -> laravel::Result<Option<User>> {
    let key_hash = hash_token(raw_key);
    let Some(mut api_key) = ApiKey::first_where(ApiKey::key_hash.eq(key_hash) & ApiKey::revoked_at.is_null()).await?
    else {
        return Ok(None);
    };

    let Some(user) = User::find(api_key.user_id).await? else {
        return Ok(None);
    };

    if user.is_disabled() {
        return Ok(None);
    }

    // Best-effort audit timestamp; don't block auth on a metadata update failure.
    if let Err(error) = update!(api_key {
        last_used_at: laravel::now()
    })
    .await
    {
        tracing::warn!(?error, api_key_id = api_key.id, "failed to update api key last_used_at");
    }

    Ok(Some(user))
}

/// Resolves a user from a reverse-proxy auth header when `PROXY_AUTH_ENABLED=true`.
///
/// Only enable this behind a trusted reverse proxy that strips client-supplied identity headers.
async fn user_for_proxy_header(request: &Request) -> laravel::Result<Option<User>> {
    let enabled = std::env::var("PROXY_AUTH_ENABLED")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
        .unwrap_or(false);
    if !enabled {
        return Ok(None);
    }
    let header_name = std::env::var("PROXY_AUTH_HEADER")
        .ok()
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "x-forwarded-user".to_string());
    let Some(raw) = request.header(&header_name).map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let lower = raw.to_ascii_lowercase();
    let mut user = User::first_where(User::email.eq(&lower)).await?;
    if user.is_none() {
        user = User::first_where(User::name.eq(raw)).await?;
    }
    Ok(user.filter(|u| !u.is_disabled()))
}

impl RequestGuard for ApiKeyGuard {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        let header_key = extract_api_key(request).map(ToOwned::to_owned);
        let cookie_key = cookie_api_key(request).map(ToOwned::to_owned);
        for key in [header_key, cookie_key].into_iter().flatten() {
            if let Some(user) = user_for_key(&key).await? {
                return Ok(Some(user));
            }
        }
        user_for_proxy_header(request).await
    }
}

fn extract_api_key(request: &Request) -> Option<&str> {
    request
        .bearer_token()
        .filter(|token| !token.is_empty())
        .or_else(|| request.header(API_KEY_HEADER).filter(|key| !key.is_empty()))
}
