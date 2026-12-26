use laravel::hash::{self, Password, PasswordHash};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde_json::json;

use crate::models::{ApiKey, User};
use crate::support::api_error::ApiError;
use crate::support::auth::{DUMMY_BCRYPT_HASH, hash_token};

pub(super) async fn authenticate_gpodder(request: &Request) -> laravel::Result<Option<User>> {
    // 1. Bearer / X-API-Key token
    let api_key_header = request
        .bearer_token()
        .filter(|t| !t.is_empty())
        .or_else(|| request.header("x-api-key").filter(|k| !k.is_empty()));
    if let Some(raw_key) = api_key_header {
        let key_hash = hash_token(raw_key);
        if let Some(api_key) = ApiKey::first_where(ApiKey::key_hash.eq(key_hash) & ApiKey::revoked_at.is_null()).await?
            && !api_key.is_expired(laravel::now().timestamp().as_second())
            && let Some(user) = User::find(api_key.user_id).await?
            && !user.is_disabled()
        {
            return Ok(Some(user));
        }
    }

    // 2. HTTP Basic Auth (email : password OR active API key)
    let Some(auth_header) = request.header("authorization") else {
        return Ok(None);
    };
    let Some(encoded) = auth_header
        .strip_prefix("Basic ")
        .or_else(|| auth_header.strip_prefix("basic "))
    else {
        return Ok(None);
    };

    let Some(decoded) = decode_base64(encoded.trim()) else {
        return Ok(None);
    };
    let Ok(creds) = String::from_utf8(decoded) else {
        return Ok(None);
    };
    let Some((raw_user, secret)) = creds.split_once(':') else {
        return Ok(None);
    };

    let email = raw_user.trim().to_ascii_lowercase();
    let limit = Limit::per(10, 5.minutes());
    let limit_key = format!("gpodder-auth:{email}|{}", request.ip());
    rate_limit::check(&limit_key, limit).await??;
    let password = Password::from(secret.to_string());
    let Some(user) = User::first_where(User::email.eq(&email)).await? else {
        let dummy = PasswordHash::from(DUMMY_BCRYPT_HASH.to_string());
        let _ = hash::check(&password, &dummy).await;
        rate_limit::hit(&limit_key, limit).await?;
        return Ok(None);
    };
    if user.is_disabled() {
        let dummy = PasswordHash::from(DUMMY_BCRYPT_HASH.to_string());
        let _ = hash::check(&password, &dummy).await;
        rate_limit::hit(&limit_key, limit).await?;
        return Ok(None);
    }

    let key_hash = hash_token(secret);
    let key_ok =
        ApiKey::first_where(ApiKey::user_id.eq(user.id) & ApiKey::key_hash.eq(key_hash) & ApiKey::revoked_at.is_null())
            .await?
            .is_some_and(|api_key| !api_key.is_expired(laravel::now().timestamp().as_second()));

    if key_ok {
        return Ok(Some(user));
    }

    if hash::check(&password, &user.password).await {
        rate_limit::clear(&limit_key).await?;
        return Ok(Some(user));
    }
    rate_limit::hit(&limit_key, limit).await?;

    Ok(None)
}

pub(super) fn unauthorized() -> Response {
    let mut res = ApiError::unauthorized("gPodder authentication required.").into_response();
    if let Ok(val) = axum::http::HeaderValue::from_str("Basic realm=\"Mion\"") {
        res.headers_mut().insert(axum::http::header::WWW_AUTHENTICATE, val);
    }
    res
}

pub async fn login(Params(_username): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(_user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    Ok(Json(json!({ "status": "ok" })).into_response())
}

pub async fn logout(Params(_username): Params<String>) -> Response {
    Json(json!({ "status": "ok" })).into_response()
}

pub(super) fn decode_base64(input: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }

    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return None;
    }

    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for chunk in bytes.as_chunks::<4>().0 {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    Some(out)
}
