use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::models::{ApiKey, User};
use crate::support::api_error::ApiError;
use crate::support::auth::{API_KEY_PREFIX, generate_token, hash_token};

#[laravel::input]
#[validate(authenticated)]
pub struct CreateApiKeyRequest {
    #[validate(required, max_length(120))]
    pub name: String,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Vec<ApiKey>>> {
    let keys = ApiKey::query()
        .filter(ApiKey::user_id.eq(user.id))
        .order_by(ApiKey::created_at.desc())
        .get()
        .await?;

    Ok(Json(keys))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<CreateApiKeyRequest>,
) -> laravel::Result<Response> {
    let name = input.name.trim();
    if name.is_empty() {
        return Ok(ApiError::bad_request("API key name must not be empty.").into_response());
    }

    let token = generate_token(API_KEY_PREFIX);
    let api_key = create!(ApiKey {
        user_id: user.id,
        name,
        key_prefix: &token.prefix,
        key_hash: &token.hash,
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

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(mut api_key) = ApiKey::first_where(ApiKey::id.eq(id) & ApiKey::user_id.eq(user.id)).await? else {
        // Return 404 for missing or foreign keys to avoid leaking record existence.
        return Ok(ApiError::not_found("API key not found.").into_response());
    };

    let current_key = request
        .bearer_token()
        .filter(|token| !token.is_empty())
        .or_else(|| request.header("x-api-key").filter(|key| !key.is_empty()));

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
