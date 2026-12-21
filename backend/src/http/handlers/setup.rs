use laravel::config::Section;
use laravel::db;
use laravel::hash::{self, Password};
use laravel::http::StatusCode;
use laravel::model::create;
use laravel::prelude::*;
use serde_json::json;

use crate::config::mion::Mion;
use crate::http::handlers::auth::with_auth_cookie;
use crate::models::{ApiKey, ROLE_ADMIN, User};
use crate::support::api_error::ApiError;
use crate::support::auth::{API_KEY_PREFIX, generate_token};

#[laravel::input]
#[validate(anyone)]
pub struct SetupRequest {
    #[validate(required, max_length(120))]
    pub name: String,
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    pub email: String,
    #[validate(required, password)]
    pub password: Password,
}

pub async fn status() -> laravel::Result<Json<serde_json::Value>> {
    let user_count = User::query().count().await?;
    Ok(Json(json!({ "needs_setup": user_count == 0 })))
}

pub async fn store(mion: Section<Mion>, Valid(input): Valid<SetupRequest>) -> laravel::Result<Response> {
    let password = hash::make(&input.password).await?;
    let token = generate_token(API_KEY_PREFIX);

    let created = db::transaction(async |_| {
        if User::query().count().await? > 0 {
            return Ok(None);
        }

        let user = create!(User {
            name: &input.name,
            email: &input.email,
            password,
            role: ROLE_ADMIN,
            email_verified_at: laravel::now(),
        })
        .await?;

        let api_key = create!(ApiKey {
            user_id: user.id,
            name: "Initial Admin",
            key_prefix: &token.prefix,
            key_hash: &token.hash,
        })
        .await?;

        Ok(Some((user, api_key)))
    })
    .await?;

    let Some((user, api_key)) = created else {
        return Ok(ApiError::conflict("Initial setup has already been completed.").into_response());
    };

    let response = (
        StatusCode::CREATED,
        Json(json!({
            "user": user,
            "api_key": api_key,
            "plaintext_key": token.plaintext,
        })),
    )
        .into_response();
    Ok(with_auth_cookie(response, &token.plaintext, &mion))
}
