use laravel::db;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::time::Timestamp;
use laravel::validation::ValidRequest;
use serde_json::json;

use crate::http::guards::require_full_api_scope;
use crate::models::{API_KEY_SCOPE_MOBILE, ApiKey, PairingCode, User};
use crate::support::api_error::ApiError;
use crate::support::auth::{API_KEY_PREFIX, generate_token, hash_token};

const PAIRING_CODE_PREFIX: &str = "mion_pair_";
const PAIRING_CODE_TTL_SECS: i64 = 600;
const DEFAULT_DEVICE_NAME: &str = "MionMobile";

#[laravel::input]
#[validate(authenticated)]
pub struct CreatePairingCodeRequest {
    #[validate(max_length(120))]
    pub device_name: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct ExchangePairingCodeRequest {
    #[validate(required, max_length(256))]
    pub code: String,
    #[validate(max_length(120))]
    pub device_name: Option<String>,
}

/// `POST /api/v1/pairing/codes` — issues a short-lived one-time pairing code.
///
/// # Errors
///
/// Returns a database error when the code cannot be stored.
pub async fn create_code(
    Authenticated(user): Authenticated<User>,
    input: ValidRequest<CreatePairingCodeRequest>,
) -> laravel::Result<Response> {
    if let Err(error) = require_full_api_scope(input.request()) {
        return Ok(error.into_response());
    }
    let name = input
        .device_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_DEVICE_NAME)
        .to_string();
    let token = generate_token(PAIRING_CODE_PREFIX);
    let now: Timestamp = laravel::now().into();
    let expires_at = Timestamp::from_second(now.as_second().saturating_add(PAIRING_CODE_TTL_SECS)).unwrap_or(now);

    create!(PairingCode {
        user_id: user.id,
        name,
        token_hash: &token.hash,
        expires_at,
    })
    .await?;

    Ok(Json(json!({
        "code": token.plaintext,
        "expires_at": expires_at.as_second(),
        "expires_in_seconds": PAIRING_CODE_TTL_SECS,
    }))
    .into_response())
}

/// `POST /api/v1/pairing/exchange` — exchanges a one-time pairing code for a mobile-scoped API key.
///
/// # Errors
///
/// Returns a database error when the code or key cannot be read or written.
pub async fn exchange(input: ValidRequest<ExchangePairingCodeRequest>) -> laravel::Result<Response> {
    let limit = Limit::per(20, 5.minutes());
    let limit_key = format!("pairing-exchange:{}", input.request().ip());
    rate_limit::check(&limit_key, limit).await??;

    let code_hash = hash_token(input.code.trim());
    let invalid = || {
        ApiError::new(
            StatusCode::UNAUTHORIZED,
            "PAIRING_CODE_INVALID",
            "Invalid or expired pairing code.",
        )
    };
    let Some(pairing) =
        PairingCode::first_where(PairingCode::token_hash.eq(&code_hash) & PairingCode::used_at.is_null()).await?
    else {
        rate_limit::hit(&limit_key, limit).await?;
        return Ok(invalid().into_response());
    };
    let now: Timestamp = laravel::now().into();
    if pairing.expires_at.as_second() <= now.as_second() {
        rate_limit::hit(&limit_key, limit).await?;
        return Ok(invalid().into_response());
    }
    let Some(user) = User::find(pairing.user_id).await? else {
        rate_limit::hit(&limit_key, limit).await?;
        return Ok(invalid().into_response());
    };
    if user.is_disabled() {
        rate_limit::hit(&limit_key, limit).await?;
        return Ok(invalid().into_response());
    }

    let name = input
        .device_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map_or_else(|| pairing.name.clone(), ToOwned::to_owned);
    let token = generate_token(API_KEY_PREFIX);
    let api_key = db::transaction(async |_| {
        let Some(mut row) =
            PairingCode::first_where(PairingCode::id.eq(pairing.id) & PairingCode::used_at.is_null()).await?
        else {
            return Ok(None);
        };
        let api_key = create!(ApiKey {
            user_id: user.id,
            name: &name,
            scope: API_KEY_SCOPE_MOBILE,
            key_prefix: &token.prefix,
            key_hash: &token.hash,
        })
        .await?;
        update!(row { used_at: Some(now) }).await?;
        Ok(Some(api_key))
    })
    .await?;
    let Some(api_key) = api_key else {
        rate_limit::hit(&limit_key, limit).await?;
        return Ok(invalid().into_response());
    };
    rate_limit::clear(&limit_key).await?;

    Ok(Json(json!({
        "api_key": api_key,
        "plaintext_key": token.plaintext,
        "user": user,
    }))
    .into_response())
}
