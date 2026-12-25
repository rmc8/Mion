use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use laravel::config::Section;
use laravel::db;
use laravel::hash::{self, Password, PasswordHash};
use laravel::http::{StatusCode, header};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::ValidRequest;
use serde_json::json;

use crate::config::mion::Mion;
use crate::models::{ApiKey, PasswordResetToken, User};
use crate::support::api_error::ApiError;
use crate::support::auth::{API_KEY_PREFIX, DUMMY_BCRYPT_HASH, generate_token, hash_token};
use crate::support::media_storage::MediaStorage;
use crate::support::totp;

const DEFAULT_DEVICE_NAME: &str = "API Client";
const PASSWORD_ROTATION_KEY_NAME: &str = "Password Change Session";
const MAX_AVATAR_LENGTH: usize = 400_000;
const AVATAR_VARIANTS: [(&str, &str, &str); 4] = [
    ("webp", "image/webp", "data:image/webp;base64,"),
    ("png", "image/png", "data:image/png;base64,"),
    ("jpg", "image/jpeg", "data:image/jpeg;base64,"),
    ("gif", "image/gif", "data:image/gif;base64,"),
];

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
    pub totp_code: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct EnableMfaRequest {
    #[validate(required, max_length(16))]
    pub code: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct DisableMfaRequest {
    #[validate(required)]
    pub password: Password,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ChangePasswordRequest {
    #[validate(required)]
    pub current_password: Password,
    #[validate(required, password)]
    pub new_password: Password,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateProfileRequest {
    #[validate(max_length(400000))]
    pub avatar: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct ForgotPasswordRequest {
    #[transform(lowercase)]
    #[validate(required, email)]
    pub email: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct ResetPasswordRequest {
    #[validate(required)]
    pub token: String,
    #[validate(required, password)]
    pub new_password: Password,
}

pub async fn login(mion: Section<Mion>, input: ValidRequest<LoginRequest>) -> laravel::Result<Response> {
    let limit = Limit::per(10, 5.minutes());
    let key = format!(
        "login:{}|{}",
        input.email.trim().to_ascii_lowercase(),
        input.request().ip()
    );
    rate_limit::check(&key, limit).await??;

    let maybe_user = User::first_where(User::email.eq(&input.email)).await?;
    let Some(mut user) = maybe_user else {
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

    if user.totp_enabled_at.is_some() {
        let Some(secret) = user.totp_secret.as_deref() else {
            return Ok(ApiError::unauthorized("MFA is misconfigured for this account.").into_response());
        };
        let Some(code) = input
            .totp_code
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            rate_limit::hit(&key, limit).await?;
            return Ok(ApiError::new(
                StatusCode::UNAUTHORIZED,
                "MFA_REQUIRED",
                "A two-factor authentication code is required.",
            )
            .into_response());
        };
        let authenticator_ok = if let Some(step) = totp::verify_code_with_step(secret, code, current_unix_seconds()) {
            let step = i64::try_from(step).unwrap_or(i64::MAX);
            if user.totp_last_used_step.is_none_or(|last| step > last) {
                update!(user {
                    totp_last_used_step: Some(step)
                })
                .await?;
                true
            } else {
                false
            }
        } else {
            false
        };
        let used_recovery = if authenticator_ok {
            false
        } else {
            consume_recovery_code_for_user(user.id, code).await?
        };
        if !authenticator_ok && !used_recovery {
            rate_limit::hit(&key, limit).await?;
            return Ok(ApiError::new(
                StatusCode::UNAUTHORIZED,
                "INVALID_MFA_CODE",
                "Invalid two-factor authentication code.",
            )
            .into_response());
        }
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

    let response = Json(json!({
        "user": user,
        "api_key": api_key,
        "plaintext_key": token.plaintext,
    }))
    .into_response();
    Ok(with_auth_cookie(response, &token.plaintext, &mion))
}

pub fn auth_cookie(token: &str, mion: &Mion) -> String {
    let mut cookie = format!("mion_auth={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age=2592000");
    if mion.cookie_secure {
        cookie.push_str("; Secure");
    }
    cookie
}

pub fn with_auth_cookie(mut response: Response, token: &str, mion: &Mion) -> Response {
    if let Ok(value) = auth_cookie(token, mion).parse() {
        response.headers_mut().insert(header::SET_COOKIE, value);
    }
    response
}

pub fn with_clear_auth_cookie(mut response: Response, mion: &Mion) -> Response {
    let mut cookie = "mion_auth=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0".to_string();
    if mion.cookie_secure {
        cookie.push_str("; Secure");
    }
    if let Ok(value) = cookie.parse() {
        response.headers_mut().insert(header::SET_COOKIE, value);
    }
    response
}

pub async fn logout(mion: Section<Mion>) -> Response {
    with_clear_auth_cookie(StatusCode::NO_CONTENT.into_response(), &mion)
}

pub async fn me(Authenticated(user): Authenticated<User>) -> Json<User> {
    Json(user)
}

fn decode_avatar(value: &str) -> Option<(&'static str, &'static str, Vec<u8>)> {
    for (extension, mime, prefix) in AVATAR_VARIANTS {
        let Some(payload) = value.strip_prefix(prefix) else {
            continue;
        };
        if payload.is_empty()
            || value.len() > MAX_AVATAR_LENGTH
            || !payload
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='))
        {
            return None;
        }
        let bytes = BASE64.decode(payload).ok()?;
        return Some((extension, mime, bytes));
    }
    None
}

fn avatar_storage(mion: &Mion) -> Result<MediaStorage, ApiError> {
    let base_path = laravel::config().app.base_path.clone();
    MediaStorage::from_config(mion, &base_path)
        .map_err(|err| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", err.to_string()))
}

async fn remove_avatar_files(storage: &MediaStorage, user_id: u64) {
    for (extension, _, _) in AVATAR_VARIANTS {
        let _ = storage.delete(&format!("avatars/{user_id}.{extension}")).await;
    }
}

/// Updates the current user's profile icon (`PATCH /api/v1/auth/profile`).
///
/// # Errors
///
/// Returns a database or storage error if persisting the profile fails.
pub async fn update_profile(
    Authenticated(mut user): Authenticated<User>,
    mion: Section<Mion>,
    Valid(input): Valid<UpdateProfileRequest>,
) -> laravel::Result<Response> {
    let storage = match avatar_storage(&mion) {
        Ok(storage) => storage,
        Err(err) => return Ok(err.into_response()),
    };
    let avatar = match input.avatar.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(value) => match decode_avatar(value) {
            Some((extension, _, bytes)) => {
                let key = format!("avatars/{}.{extension}", user.id);
                remove_avatar_files(&storage, user.id).await;
                if let Err(err) = storage.put_bytes(&key, &bytes).await {
                    return Ok(
                        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", err.to_string())
                            .into_response(),
                    );
                }
                Some(format!(
                    "/api/v1/users/{}/avatar?v={}",
                    user.id,
                    laravel::now().timestamp()
                ))
            }
            None => {
                return Ok(ApiError::bad_request(
                    "Avatar must be a PNG, JPEG, WebP, or GIF image data URL under 400 KB.",
                )
                .into_response());
            }
        },
    };
    if avatar.is_none() {
        remove_avatar_files(&storage, user.id).await;
    }
    update!(user { avatar: avatar.clone() }).await?;
    Ok(Json(user).into_response())
}

/// `GET /api/v1/users/{id}/avatar` — serves a stored profile icon.
///
/// # Errors
///
/// Returns a database or storage error if loading the icon fails.
pub async fn user_avatar(
    Authenticated(_user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    let Some(user) = User::find(id).await? else {
        return Ok(ApiError::not_found("User not found.").into_response());
    };
    let storage = match avatar_storage(&mion) {
        Ok(storage) => storage,
        Err(err) => return Ok(err.into_response()),
    };
    for (extension, mime, _) in AVATAR_VARIANTS {
        match storage.read_bytes(&format!("avatars/{id}.{extension}")).await {
            Ok(Some(bytes)) => {
                return Ok((
                    [
                        (header::CONTENT_TYPE, mime.to_string()),
                        (header::CACHE_CONTROL, "private, max-age=3600".to_string()),
                    ],
                    bytes,
                )
                    .into_response());
            }
            Ok(None) => {}
            Err(err) => {
                return Ok(
                    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", err.to_string()).into_response(),
                );
            }
        }
    }
    if let Some(avatar) = user.avatar.as_deref().filter(|value| value.starts_with("data:"))
        && let Some((_, mime, bytes)) = decode_avatar(avatar)
    {
        return Ok(([(header::CONTENT_TYPE, mime.to_string())], bytes).into_response());
    }
    Ok(ApiError::not_found("Avatar not found.").into_response())
}

fn current_unix_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

/// Atomically consumes a recovery code, retrying if another request updated the stored list.
async fn consume_recovery_code_for_user(user_id: u64, code: &str) -> laravel::Result<bool> {
    for _ in 0..3 {
        let Some(current) = User::find(user_id).await? else {
            return Ok(false);
        };
        let Some(stored) = current.totp_recovery_codes.clone() else {
            return Ok(false);
        };
        let Some(remaining) = totp::consume_recovery_code(&stored, code) else {
            return Ok(false);
        };
        let next = serde_json::to_string(&remaining)
            .map_err(|err| laravel::Error::from(std::io::Error::new(std::io::ErrorKind::InvalidData, err)))?;
        let affected = db::query!(
            "UPDATE users SET totp_recovery_codes = {next} WHERE id = {user_id} AND totp_recovery_codes = {stored}"
        )
        .update()
        .await?;
        if affected == 1 {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Returns whether MFA is enabled for the current user (`GET /api/v1/auth/mfa`).
pub async fn mfa_status(Authenticated(user): Authenticated<User>) -> Json<serde_json::Value> {
    Json(json!({
        "enabled": user.totp_enabled_at.is_some(),
        "pending": user.totp_secret.is_some() && user.totp_enabled_at.is_none(),
    }))
}

/// Starts TOTP enrollment and returns the shared secret (`POST /api/v1/auth/mfa/setup`).
pub async fn mfa_setup(Authenticated(mut user): Authenticated<User>) -> laravel::Result<Response> {
    if user.totp_enabled_at.is_some() {
        return Ok(ApiError::conflict("Disable MFA before enrolling again.").into_response());
    }
    let secret = totp::generate_secret();
    update!(user {
        totp_secret: Some(secret.clone()),
        totp_last_used_step: None::<i64>
    })
    .await?;
    let label = format!("Mion:{}", user.email);
    let encoded_label: String = url::form_urlencoded::byte_serialize(label.as_bytes()).collect();
    let otpauth =
        format!("otpauth://totp/{encoded_label}?secret={secret}&issuer=Mion&algorithm=SHA1&digits=6&period=30");
    Ok(Json(json!({ "secret": secret, "otpauth_url": otpauth })).into_response())
}

/// Confirms a TOTP code, enables MFA, and returns one-time recovery codes (`POST /api/v1/auth/mfa/enable`).
pub async fn mfa_enable(
    Authenticated(mut user): Authenticated<User>,
    Valid(input): Valid<EnableMfaRequest>,
) -> laravel::Result<Response> {
    if user.totp_enabled_at.is_some() {
        return Ok(ApiError::conflict("MFA is already enabled.").into_response());
    }
    let Some(secret) = user.totp_secret.as_deref() else {
        return Ok(ApiError::bad_request("Start MFA setup before enabling it.").into_response());
    };
    let Some(step) = totp::verify_code_with_step(secret, &input.code, current_unix_seconds()) else {
        return Ok(ApiError::bad_request("Invalid authentication code.").into_response());
    };
    let step = i64::try_from(step).unwrap_or(i64::MAX);
    let recovery_codes = totp::generate_recovery_codes(8);
    let hashes: Vec<String> = recovery_codes
        .iter()
        .map(|code| totp::hash_recovery_code(code))
        .collect();
    update!(user {
        totp_enabled_at: Some(laravel::now()),
        totp_recovery_codes: Some(serde_json::to_string(&hashes).unwrap_or_default()),
        totp_last_used_step: Some(step),
    })
    .await?;
    Ok(Json(json!({ "enabled": true, "recovery_codes": recovery_codes })).into_response())
}

/// Disables MFA after confirming the account password (`POST /api/v1/auth/mfa/disable`).
pub async fn mfa_disable(
    Authenticated(mut user): Authenticated<User>,
    Valid(input): Valid<DisableMfaRequest>,
) -> laravel::Result<Response> {
    if !hash::check(&input.password, &user.password).await {
        return Ok(ApiError::bad_request("Current password is incorrect.").into_response());
    }
    update!(user {
        totp_secret: None::<String>,
        totp_enabled_at: None::<laravel::time::Timestamp>,
        totp_recovery_codes: None::<String>,
        totp_last_used_step: None::<i64>,
    })
    .await?;
    Ok(Json(json!({ "enabled": false })).into_response())
}

pub async fn update_password(
    Authenticated(mut user): Authenticated<User>,
    mion: Section<Mion>,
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

    let response = Json(json!({
        "status": "password_updated",
        "api_key": api_key,
        "plaintext_key": token.plaintext,
    }))
    .into_response();
    Ok(with_auth_cookie(response, &token.plaintext, &mion))
}

/// Requests a password reset email (`POST /api/v1/auth/password/forgot`).
///
/// Always returns 200 to avoid leaking whether an email address is registered.
pub async fn forgot_password(
    mion: Section<Mion>,
    input: ValidRequest<ForgotPasswordRequest>,
) -> laravel::Result<Response> {
    let limit = Limit::per(5, 10.minutes());
    let key = format!(
        "pw-reset:{}|{}",
        input.email.trim().to_ascii_lowercase(),
        input.request().ip()
    );
    rate_limit::check(&key, limit).await??;
    rate_limit::hit(&key, limit).await?;

    let settings = crate::http::handlers::server_settings::load_settings(&mion).await;
    let Some(smtp_config) = crate::services::smtp::SmtpConfig::from_settings(&settings) else {
        return Ok(Json(json!({
            "status": "accepted",
            "message": "If the account exists and SMTP is configured, a reset email has been sent."
        }))
        .into_response());
    };

    if let Some(user) = User::first_where(User::email.eq(&input.email)).await?
        && !user.is_disabled()
    {
        let token = generate_token("mion_rst_");
        let expires_at = laravel::now()
            .checked_add(3600.seconds())
            .unwrap_or_else(|_| laravel::now());
        let _ = create!(PasswordResetToken {
            user_id: user.id,
            token_hash: &token.hash,
            expires_at,
        })
        .await?;
        let base_url = settings.app_public_url.trim().trim_end_matches('/');
        let reset_line = if base_url.is_empty() {
            format!("Reset token: {}", token.plaintext)
        } else {
            format!("{base_url}/reset-password?token={}", token.plaintext)
        };
        let body = format!(
            "A password reset was requested for your Mion account.\n\n{reset_line}\n\nThis token expires in 1 hour. If you did not request this, you can safely ignore this email.\n"
        );
        if let Err(err) =
            crate::services::smtp::send_email(&smtp_config, &user.email, "Mion password reset", &body).await
        {
            tracing::warn!(error = %err, "Failed to send password reset email");
        }
    }

    Ok(Json(json!({
        "status": "accepted",
        "message": "If the account exists and SMTP is configured, a reset email has been sent."
    }))
    .into_response())
}

/// Completes a password reset using a one-time token (`POST /api/v1/auth/password/reset`).
pub async fn reset_password(
    mion: Section<Mion>,
    Valid(input): Valid<ResetPasswordRequest>,
) -> laravel::Result<Response> {
    let raw_token = input.token.trim();
    if raw_token.is_empty() {
        return Ok(ApiError::bad_request("Reset token is required.").into_response());
    }
    let token_hash = hash_token(raw_token);
    let Some(mut record) = PasswordResetToken::first_where(PasswordResetToken::token_hash.eq(&token_hash)).await?
    else {
        return Ok(ApiError::bad_request("Invalid or expired reset token.").into_response());
    };
    let now = laravel::now();
    if record.used_at.is_some() || record.expires_at < now.timestamp() {
        return Ok(ApiError::bad_request("Invalid or expired reset token.").into_response());
    }
    let Some(mut user) = User::find(record.user_id).await? else {
        return Ok(ApiError::bad_request("Invalid or expired reset token.").into_response());
    };
    if user.is_disabled() {
        return Ok(ApiError::forbidden("This account is disabled.").into_response());
    }

    let password = hash::make(&input.new_password).await?;
    let api_token = generate_token(API_KEY_PREFIX);
    let user_id = user.id;

    let api_key = db::transaction(async |_| {
        update!(record {
            used_at: Some(now.clone())
        })
        .await?;
        update!(user { password }).await?;
        db::query!("UPDATE api_keys SET revoked_at = {now} WHERE user_id = {user_id} AND revoked_at IS NULL")
            .update()
            .await?;
        create!(ApiKey {
            user_id,
            name: PASSWORD_ROTATION_KEY_NAME,
            key_prefix: &api_token.prefix,
            key_hash: &api_token.hash,
        })
        .await
    })
    .await?;

    let response = Json(json!({
        "status": "password_reset",
        "api_key": api_key,
        "plaintext_key": api_token.plaintext,
    }))
    .into_response();
    Ok(with_auth_cookie(response, &api_token.plaintext, &mion))
}
