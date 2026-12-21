use laravel::db;
use laravel::hash::{self, Password, PasswordHash};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::ValidRequest;
use serde_json::json;

use crate::models::{ApiKey, User};
use crate::support::api_error::ApiError;
use crate::support::auth::{API_KEY_PREFIX, generate_token};

const DEFAULT_DEVICE_NAME: &str = "API Client";
const PASSWORD_ROTATION_KEY_NAME: &str = "Password Change Session";
// Used to equalize response time when a user does not exist or is disabled.
const DUMMY_BCRYPT_HASH: &str = "$2b$12$C6UzMDM.H6dfI/f/IKcEeO7eW8x7xG0xG0xG0xG0xG0xG0xG0xG0u";

#[laravel::input]
#[validate(anyone)]
pub struct LoginRequest {
    #[transform(lowercase)]
    #[validate(required, email)]
    pub email: String,
    #[validate(required)]
    pub password: Password,
    #[validate(max_length(120))]
    pub device_name: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ChangePasswordRequest {
    #[validate(required)]
    pub current_password: Password,
    #[validate(required, password)]
    pub new_password: Password,
}

pub async fn login(input: ValidRequest<LoginRequest>) -> laravel::Result<Response> {
    let limit = Limit::per(10, 5.minutes());
    let key = format!(
        "login:{}|{}",
        input.email.trim().to_ascii_lowercase(),
        input.request().ip()
    );
    rate_limit::check(&key, limit).await??;

    let maybe_user = User::first_where(User::email.eq(&input.email)).await?;
    let Some(user) = maybe_user else {
        let dummy = PasswordHash::from(DUMMY_BCRYPT_HASH.to_string());
        let _ = hash::check(&input.password, &dummy).await;
        rate_limit::hit(&key, limit).await?;
        return Ok(ApiError::unauthorized("Invalid email or password.").into_response());
    };

    let password_matches = hash::check(&input.password, &user.password).await;
    if user.is_disabled() || !password_matches {
        rate_limit::hit(&key, limit).await?;
        return Ok(ApiError::unauthorized("Invalid email or password.").into_response());
    }

    rate_limit::clear(&key).await?;

    let device_name = input
        .device_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(DEFAULT_DEVICE_NAME);

    let token = generate_token(API_KEY_PREFIX);
    let api_key = create!(ApiKey {
        user_id: user.id,
        name: device_name,
        key_prefix: &token.prefix,
        key_hash: &token.hash,
    })
    .await?;

    Ok(Json(json!({
        "user": user,
        "api_key": api_key,
        "plaintext_key": token.plaintext,
    }))
    .into_response())
}

pub async fn me(Authenticated(user): Authenticated<User>) -> Json<User> {
    Json(user)
}

pub async fn update_password(
    Authenticated(mut user): Authenticated<User>,
    Valid(input): Valid<ChangePasswordRequest>,
) -> laravel::Result<Response> {
    if !hash::check(&input.current_password, &user.password).await {
        return Ok(ApiError::bad_request("Current password is incorrect.").into_response());
    }

    let password = hash::make(&input.new_password).await?;
    let token = generate_token(API_KEY_PREFIX);
    let now = laravel::now();
    let user_id = user.id;

    let api_key = db::transaction(async |_| {
        update!(user { password }).await?;

        db::query!("UPDATE api_keys SET revoked_at = {now} WHERE user_id = {user_id} AND revoked_at IS NULL")
            .update()
            .await?;

        create!(ApiKey {
            user_id,
            name: PASSWORD_ROTATION_KEY_NAME,
            key_prefix: &token.prefix,
            key_hash: &token.hash,
        })
        .await
    })
    .await?;

    Ok(Json(json!({
        "status": "password_updated",
        "api_key": api_key,
        "plaintext_key": token.plaintext,
    }))
    .into_response())
}
