use laravel::hash::{self, PasswordHash};
use laravel::http::StatusCode;
use laravel::model::update;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::http::handlers::feeds;
use crate::models::{EpisodeBookmark, User};
use crate::support::auth::{DUMMY_BCRYPT_HASH, app_secret};
use crate::support::signed_token;
use crate::support::totp;

use super::serialize::{abs_user_json, bookmark_json};
use super::{ABS_PURPOSE, ABS_TOKEN_TTL_SECS};

#[derive(Debug, Deserialize)]
struct LoginBody {
    username: Option<String>,
    password: Option<String>,
    #[serde(alias = "totpCode", alias = "otp")]
    totp_code: Option<String>,
}

pub(super) fn json_error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

pub(super) fn unauthorized() -> Response {
    json_error(StatusCode::UNAUTHORIZED, "Unauthorized")
}

pub(super) async fn request_user(request: &Request) -> laravel::Result<Option<User>> {
    let token = request
        .bearer_token()
        .or_else(|| request.header("x-api-key"))
        .map(str::trim)
        .filter(|token| !token.is_empty());
    let Some(token) = token else {
        return Ok(None);
    };
    if let Some(secret) = app_secret()
        && let Some(claims) = signed_token::verify(&secret, ABS_PURPOSE, token, signed_token::now_unix_seconds())
        && let Some(user) = User::find(claims.user_id).await?
        && !user.is_disabled()
    {
        return Ok(Some(user));
    }
    if let Some(user) = feeds::user_for_feed_token(token).await?
        && !user.is_disabled()
    {
        return Ok(Some(user));
    }
    Ok(None)
}

pub(super) async fn read_json_body(request: Request, limit: usize) -> Option<Vec<u8>> {
    let body = request.into_http().into_body();
    axum::body::to_bytes(body, limit).await.ok().map(|bytes| bytes.to_vec())
}

/// `GET /abs/api/status`
pub async fn status() -> Json<Value> {
    Json(json!({
        "serverVersion": "2.0.0-mion",
        "isInit": false,
        "authMethods": ["local"]
    }))
}

/// `POST /abs/api/login`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn login(request: Request) -> laravel::Result<Response> {
    let ip = request.ip().to_string();
    let Some(bytes) = read_json_body(request, 64 * 1024).await else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid request body"));
    };
    let Ok(body) = serde_json::from_slice::<LoginBody>(&bytes) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid JSON body"));
    };
    let username = body
        .username
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("")
        .to_string();
    let password = body.password.unwrap_or_default();
    let limit = Limit::per(10, 5.minutes());
    let key = format!("abs-login:{username}|{ip}");
    rate_limit::check(&key, limit).await??;

    let mut user = User::first_where(User::email.eq(username.to_ascii_lowercase())).await?;
    if user.is_none() {
        user = User::first_where(User::name.eq(&username)).await?;
    }
    let Some(user) = user else {
        let dummy = PasswordHash::from(DUMMY_BCRYPT_HASH.to_string());
        let _ = hash::check(&password, &dummy).await;
        rate_limit::hit(&key, limit).await?;
        return Ok(json_error(StatusCode::UNAUTHORIZED, "Invalid username or password"));
    };
    let matches = hash::check(&password, &user.password).await;
    if user.is_disabled() || !matches {
        rate_limit::hit(&key, limit).await?;
        return Ok(json_error(StatusCode::UNAUTHORIZED, "Invalid username or password"));
    }
    let mut user = user;
    if user.totp_enabled_at.is_some() {
        let Some(secret) = user.totp_secret.as_deref() else {
            return Ok(json_error(
                StatusCode::UNAUTHORIZED,
                "MFA is misconfigured for this account",
            ));
        };
        let Some(code) = body
            .totp_code
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            return Ok(json_error(StatusCode::UNAUTHORIZED, "MFA code required"));
        };
        let now = signed_token::now_unix_seconds();
        let Some(step) = totp::verify_code_with_step(secret, code, now) else {
            rate_limit::hit(&key, limit).await?;
            return Ok(json_error(StatusCode::UNAUTHORIZED, "Invalid MFA code"));
        };
        let step = i64::try_from(step).unwrap_or(i64::MAX);
        if user.totp_last_used_step.is_some_and(|last| step <= last) {
            rate_limit::hit(&key, limit).await?;
            return Ok(json_error(StatusCode::UNAUTHORIZED, "MFA code already used"));
        }
        update!(user {
            totp_last_used_step: Some(step)
        })
        .await?;
    }
    rate_limit::clear(&key).await?;
    let Some(secret) = app_secret() else {
        return Ok(json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "APP_KEY is not configured",
        ));
    };
    let token = signed_token::issue(
        &secret,
        ABS_PURPOSE,
        user.id,
        None,
        ABS_TOKEN_TTL_SECS,
        signed_token::now_unix_seconds(),
    );
    let mut user_json = abs_user_json(&user);
    if let Some(obj) = user_json.as_object_mut() {
        obj.insert("token".to_string(), json!(token));
    }
    Ok(Json(json!({
        "user": user_json,
        "accessToken": token,
        "refreshToken": token,
    }))
    .into_response())
}

/// `GET /abs/api/me`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn me(request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let rows = EpisodeBookmark::query()
        .filter(EpisodeBookmark::user_id.eq(user.id))
        .order_by(EpisodeBookmark::created_at.desc())
        .get()
        .await?;
    let bookmarks: Vec<Value> = rows.iter().map(bookmark_json).collect();
    let mut user_json = abs_user_json(&user);
    user_json["bookmarks"] = json!(bookmarks);
    Ok(Json(json!({
        "user": user_json,
        "accessToken": Value::Null,
        "refreshToken": Value::Null
    }))
    .into_response())
}
