use laravel::db;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::ValidRequest;
use serde_json::json;

use crate::http::guards::{presented_api_key, require_full_api_scope};
use crate::models::{API_KEY_SCOPE_FULL, API_KEY_SCOPES, ApiKey, User};
use crate::support::api_error::ApiError;
use crate::support::auth::{API_KEY_PREFIX, generate_token, hash_token};

const REVOKED_KEY_RETENTION_SECS: i64 = 24 * 60 * 60;
const MAX_KEY_EXPIRY_DAYS: i64 = 3650;

#[laravel::input]
#[validate(authenticated)]
pub struct CreateApiKeyRequest {
    #[validate(required, max_length(120))]
    pub name: String,
    pub scope: Option<String>,
    pub expires_in_days: Option<i64>,
}

fn resolve_expiry(expires_in_days: Option<i64>) -> Result<Option<Timestamp>, ApiError> {
    match expires_in_days {
        None | Some(0) => Ok(None),
        Some(days) if (1..=MAX_KEY_EXPIRY_DAYS).contains(&days) => {
            let now: Timestamp = laravel::now().into();
            Timestamp::from_second(now.as_second().saturating_add(days * 86_400))
                .map(Some)
                .map_err(|_| ApiError::bad_request("Invalid API key expiry."))
        }
        Some(_) => Err(ApiError::bad_request(format!(
            "expires_in_days must be between 1 and {MAX_KEY_EXPIRY_DAYS} (0 = unlimited)."
        ))),
    }
}

/// `GET /api/v1/api-keys` — list API keys for the current user.
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    if let Err(error) = require_full_api_scope(&request) {
        return Ok(error.into_response());
    }
    let cutoff = laravel::now().timestamp().as_second() - REVOKED_KEY_RETENTION_SECS;
    let keys: Vec<ApiKey> = ApiKey::query()
        .filter(ApiKey::user_id.eq(user.id))
        .order_by(ApiKey::created_at.desc())
        .get()
        .await?
        .into_iter()
        .filter(|key| key.revoked_at.is_none_or(|revoked_at| revoked_at.as_second() > cutoff))
        .collect();

    Ok(Json(keys).into_response())
}

/// `POST /api/v1/api-keys` — create a full-scoped or mobile-scoped API key.
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    input: ValidRequest<CreateApiKeyRequest>,
) -> laravel::Result<Response> {
    if let Err(error) = require_full_api_scope(input.request()) {
        return Ok(error.into_response());
    }
    let name = input.name.trim();
    if name.is_empty() {
        return Ok(ApiError::bad_request("API key name must not be empty.").into_response());
    }
    let scope = input
        .scope
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(API_KEY_SCOPE_FULL);
    if !API_KEY_SCOPES.contains(&scope) {
        return Ok(ApiError::bad_request("scope must be one of: full, mobile.").into_response());
    }
    let expires_at = match resolve_expiry(input.expires_in_days) {
        Ok(expires_at) => expires_at,
        Err(error) => return Ok(error.into_response()),
    };

    let token = generate_token(API_KEY_PREFIX);
    let api_key = create!(ApiKey {
        user_id: user.id,
        name,
        scope: scope.to_string(),
        key_prefix: &token.prefix,
        key_hash: &token.hash,
        expires_at,
    })
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "api_key": api_key,
            "plaintext_key": token.plaintext,
        })),
    )
        .into_response())
}

/// `POST /api/v1/api-keys/{id}/rotate` — issues a replacement key and revokes the old one.
///
/// # Errors
///
/// Returns a database error if the replacement key cannot be stored.
pub async fn rotate(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    request: Request,
) -> laravel::Result<Response> {
    if let Err(error) = require_full_api_scope(&request) {
        return Ok(error.into_response());
    }
    let Some(existing) = ApiKey::first_where(ApiKey::id.eq(id) & ApiKey::user_id.eq(user.id)).await? else {
        return Ok(ApiError::not_found("API key not found.").into_response());
    };
    if existing.is_revoked() {
        return Ok(ApiError::new(
            StatusCode::BAD_REQUEST,
            "CANNOT_ROTATE_REVOKED_KEY",
            "Revoked API keys cannot be rotated.",
        )
        .into_response());
    }
    if existing.is_expired(laravel::now().timestamp().as_second()) {
        return Ok(ApiError::new(
            StatusCode::BAD_REQUEST,
            "API_KEY_EXPIRED",
            "Expired API keys cannot be rotated.",
        )
        .into_response());
    }

    let token = generate_token(API_KEY_PREFIX);
    let Some(api_key) = db::transaction(async |_| {
        let Some(mut current) = ApiKey::first_where(ApiKey::id.eq(existing.id) & ApiKey::user_id.eq(user.id)).await?
        else {
            return Ok(None);
        };
        if current.is_revoked() || current.is_expired(laravel::now().timestamp().as_second()) {
            return Ok(None);
        }
        let api_key = create!(ApiKey {
            user_id: user.id,
            name: current.name.clone(),
            scope: current.scope.clone(),
            key_prefix: &token.prefix,
            key_hash: &token.hash,
            expires_at: current.expires_at,
        })
        .await?;
        update!(current {
            revoked_at: laravel::now()
        })
        .await?;
        Ok(Some(api_key))
    })
    .await?
    else {
        return Ok(ApiError::not_found("API key not found or already revoked.").into_response());
    };

    Ok(Json(json!({
        "api_key": api_key,
        "plaintext_key": token.plaintext,
    }))
    .into_response())
}

/// `POST /api/v1/auth/api-key/rotate` — rotates the API key presented in the request headers.
///
/// # Errors
///
/// Returns a database error if the replacement key cannot be stored.
pub async fn rotate_current(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let Some(raw_key) = presented_api_key(&request).map(ToOwned::to_owned) else {
        return Ok(ApiError::new(
            StatusCode::BAD_REQUEST,
            "NO_API_KEY_PRESENTED",
            "Rotating the current API key requires an Authorization: Bearer or X-API-Key header.",
        )
        .into_response());
    };
    let key_hash = hash_token(&raw_key);

    let token = generate_token(API_KEY_PREFIX);
    let Some(api_key) = db::transaction(async |_| {
        let Some(mut current) = ApiKey::first_where(
            ApiKey::key_hash.eq(&key_hash) & ApiKey::user_id.eq(user.id) & ApiKey::revoked_at.is_null(),
        )
        .await?
        else {
            return Ok(None);
        };
        if current.is_expired(laravel::now().timestamp().as_second()) {
            return Ok(None);
        }
        let api_key = create!(ApiKey {
            user_id: user.id,
            name: current.name.clone(),
            scope: current.scope.clone(),
            key_prefix: &token.prefix,
            key_hash: &token.hash,
            expires_at: current.expires_at,
        })
        .await?;
        update!(current {
            revoked_at: laravel::now()
        })
        .await?;
        Ok(Some(api_key))
    })
    .await?
    else {
        return Ok(ApiError::unauthorized("Presented API key was not found or already revoked.").into_response());
    };

    Ok(Json(json!({
        "api_key": api_key,
        "plaintext_key": token.plaintext,
    }))
    .into_response())
}

/// `DELETE /api/v1/api-keys/{id}` — revoke an API key.
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    request: Request,
) -> laravel::Result<Response> {
    if let Err(error) = require_full_api_scope(&request) {
        return Ok(error.into_response());
    }
    let Some(mut api_key) = ApiKey::first_where(ApiKey::id.eq(id) & ApiKey::user_id.eq(user.id)).await? else {
        // Return 404 for missing or foreign keys to avoid leaking record existence.
        return Ok(ApiError::not_found("API key not found.").into_response());
    };

    let current_key = presented_api_key(&request);

    if let Some(raw_key) = current_key
        && api_key.key_hash == hash_token(raw_key)
    {
        return Ok(ApiError::new(
            StatusCode::BAD_REQUEST,
            "CANNOT_REVOKE_CURRENT_KEY",
            "Cannot revoke the API key currently in use.",
        )
        .into_response());
    }

    if !api_key.is_revoked() {
        update!(api_key {
            revoked_at: laravel::now()
        })
        .await?;
    }

    Ok(StatusCode::NO_CONTENT.into_response())
}
