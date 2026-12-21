use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::model::update;
use laravel::prelude::*;

use crate::models::{ApiKey, User};
use crate::support::auth::hash_token;

const API_KEY_HEADER: &str = "x-api-key";

#[singleton]
pub struct ApiKeyGuard;

impl RequestGuard for ApiKeyGuard {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        let Some(raw_key) = extract_api_key(request) else {
            return Ok(None);
        };

        let key_hash = hash_token(raw_key);
        let Some(mut api_key) =
            ApiKey::first_where(ApiKey::key_hash.eq(key_hash) & ApiKey::revoked_at.is_null()).await?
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
}

fn extract_api_key(request: &Request) -> Option<&str> {
    request
        .bearer_token()
        .filter(|token| !token.is_empty())
        .or_else(|| request.header(API_KEY_HEADER).filter(|key| !key.is_empty()))
}
