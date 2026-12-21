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
use crate::models::{ApiKey, User};
use crate::support::api_error::ApiError;
use crate::support::auth::{API_KEY_PREFIX, DUMMY_BCRYPT_HASH, generate_token};
use crate::support::totp;

const DEFAULT_DEVICE_NAME: &str = "API Client";
const PASSWORD_ROTATION_KEY_NAME: &str = "Password Change Session";
const MAX_AVATAR_LENGTH: usize = 400_000;
const AVATAR_PREFIXES: [&str; 4] = [
    "data:image/png;base64,",
    "data:image/jpeg;base64,",
    "data:image/webp;base64,",
    "data:image/gif;base64,",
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

fn is_valid_avatar(value: &str) -> bool {
    let Some(payload) = AVATAR_PREFIXES.iter().find_map(|prefix| value.strip_prefix(prefix)) else {
        return false;
    };
    !payload.is_empty()
        && value.len() <= MAX_AVATAR_LENGTH
        && payload
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'='))
}

/// Updates the current user's profile icon (`PATCH /api/v1/auth/profile`).
///
/// # Errors
///
/// Returns a database error if persisting the profile fails.
pub async fn update_profile(
    Authenticated(mut user): Authenticated<User>,
    Valid(input): Valid<UpdateProfileRequest>,
) -> laravel::Result<Response> {
    let avatar = match input.avatar.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(value) if is_valid_avatar(value) => Some(value.to_string()),
        Some(_) => {
            return Ok(
                ApiError::bad_request("Avatar must be a PNG, JPEG, WebP, or GIF image data URL under 400 KB.")
                    .into_response(),
            );
        }
    };
    update!(user { avatar: avatar.clone() }).await?;
    Ok(Json(user).into_response())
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
