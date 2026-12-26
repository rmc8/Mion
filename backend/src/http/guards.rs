use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::model::update;
use laravel::prelude::*;

use crate::models::{API_KEY_SCOPE_FULL, API_KEY_SCOPE_MOBILE, ApiKey, ROLE_USER, User};
use crate::support::api_error::ApiError;
use crate::support::auth::hash_token;

const API_KEY_HEADER: &str = "x-api-key";
const AUTH_COOKIE: &str = "mion_auth";

#[singleton]
pub struct ApiKeyGuard;

/// Authentication context attached to requests that presented an API key.
#[derive(Clone, Debug)]
pub struct ApiKeyContext {
    pub key_id: u64,
    pub scope: String,
}

struct ResolvedKey {
    user: User,
    key_id: u64,
    scope: String,
}

/// Returns the API key presented in the Authorization / X-API-Key header, if any.
pub(crate) fn presented_api_key(request: &Request) -> Option<&str> {
    extract_api_key(request)
}

/// Rejects scoped (mobile) keys on endpoints that manage API keys.
pub(crate) fn require_full_api_scope(request: &Request) -> Result<(), ApiError> {
    if request
        .extension::<ApiKeyContext>()
        .is_some_and(|context| context.scope != API_KEY_SCOPE_FULL)
    {
        return Err(ApiError::forbidden(
            "This API key scope does not allow managing API keys.",
        ));
    }
    Ok(())
}

fn cookie_api_key(request: &Request) -> Option<&str> {
    let header = request.header("cookie")?;
    header.split(';').find_map(|part| {
        let (name, value) = part.trim().split_once('=')?;
        (name == AUTH_COOKIE && !value.is_empty()).then_some(value)
    })
}

async fn user_for_key(raw_key: &str) -> laravel::Result<Option<ResolvedKey>> {
    let key_hash = hash_token(raw_key);
    let Some(mut api_key) = ApiKey::first_where(ApiKey::key_hash.eq(key_hash) & ApiKey::revoked_at.is_null()).await?
    else {
        return Ok(None);
    };
    if api_key.is_expired(laravel::now().timestamp().as_second()) {
        return Ok(None);
    }
    let key_id = api_key.id;
    let scope = api_key.scope.clone();

    let Some(mut user) = User::find(api_key.user_id).await? else {
        return Ok(None);
    };

    if user.is_disabled() {
        return Ok(None);
    }

    // Mobile-scoped keys act as a regular user even when the account has a manager/admin role.
    if scope == API_KEY_SCOPE_MOBILE && user.can_manage_library() {
        user.role = ROLE_USER.to_string();
    }

    // Best-effort audit timestamp; don't block auth on a metadata update failure.
    if let Err(error) = update!(api_key {
        last_used_at: laravel::now()
    })
    .await
    {
        tracing::warn!(?error, api_key_id = key_id, "failed to update api key last_used_at");
    }

    Ok(Some(ResolvedKey { user, key_id, scope }))
}

/// Resolves a user from a reverse-proxy auth header when `PROXY_AUTH_ENABLED=true`.
///
/// Only enable this behind a trusted reverse proxy that strips client-supplied identity headers.
async fn user_for_proxy_header(request: &Request) -> laravel::Result<Option<User>> {
    let enabled = std::env::var("PROXY_AUTH_ENABLED")
        .is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"));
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
            if let Some(resolved) = user_for_key(&key).await? {
                request.extensions_mut().insert(ApiKeyContext {
                    key_id: resolved.key_id,
                    scope: resolved.scope,
                });
                return Ok(Some(resolved.user));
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
