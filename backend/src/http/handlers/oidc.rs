use std::time::Duration;

use laravel::config::Section;
use laravel::hash::{self, Password};
use laravel::http::{StatusCode, header};
use laravel::model::create;
use laravel::prelude::*;
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use url::Url;

use crate::config::mion::Mion;
use crate::models::{ApiKey, User};
use crate::support::api_error::ApiError;
use crate::support::auth::{API_KEY_PREFIX, generate_token};
use crate::support::{http, ssrf};

const OIDC_TIMEOUT: Duration = Duration::from_secs(10);
const OIDC_STATE_TTL_SECS: u64 = 600;
const MAX_OIDC_RESPONSE_BYTES: usize = 1024 * 1024;
const USER_AGENT: &str = "Mion/0.1 (+https://github.com/rmc8/Mion)";

#[derive(Debug, Deserialize)]
struct DiscoveryDoc {
    authorization_endpoint: String,
    token_endpoint: String,
    userinfo_endpoint: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct PendingOidcState {
    code_verifier: String,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
}

#[derive(Debug, Deserialize)]
struct UserInfo {
    email: Option<String>,
    email_verified: Option<bool>,
    name: Option<String>,
    preferred_username: Option<String>,
}

#[laravel::query]
pub struct CallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

fn is_configured(mion: &Mion) -> bool {
    mion.oidc_enabled
        && !mion.oidc_issuer_url.trim().is_empty()
        && !mion.oidc_client_id.trim().is_empty()
        && !mion.oidc_client_secret.trim().is_empty()
        && !mion.oidc_redirect_uri.trim().is_empty()
}

/// Returns public OIDC availability for the login UI (`GET /api/v1/auth/oidc/config`).
pub async fn config(mion: Section<Mion>) -> Json<serde_json::Value> {
    let enabled = is_configured(&mion);
    Json(json!({
        "enabled": enabled,
        "provider_name": mion.oidc_provider_name,
        "login_url": enabled.then_some("/api/v1/auth/oidc/login"),
    }))
}

/// Starts an OIDC Authorization Code + PKCE (S256) flow (`GET /api/v1/auth/oidc/login`).
pub async fn login(mion: Section<Mion>) -> laravel::Result<Response> {
    if !is_configured(&mion) {
        return Ok(ApiError::not_found("OIDC authentication is not enabled.").into_response());
    }

    let doc = match fetch_discovery(&mion).await {
        Ok(d) => d,
        Err(msg) => {
            return Ok(ApiError::new(StatusCode::BAD_GATEWAY, "OIDC_ERROR", msg).into_response());
        }
    };

    let state = random_url_token(24);
    let code_verifier = random_url_token(32);
    let code_challenge = pkce_s256(&code_verifier);

    let cache_key = format!("oidc_state:{state}");
    let pending = PendingOidcState { code_verifier };
    laravel::cache::put(&cache_key, &pending, Duration::from_secs(OIDC_STATE_TTL_SECS)).await?;

    let Ok(mut auth_url) = Url::parse(&doc.authorization_endpoint) else {
        return Ok(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "OIDC_ERROR",
            "Invalid authorization_endpoint in OIDC discovery document.",
        )
        .into_response());
    };

    auth_url
        .query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", mion.oidc_client_id.trim())
        .append_pair("redirect_uri", mion.oidc_redirect_uri.trim())
        .append_pair("scope", mion.oidc_scopes.trim())
        .append_pair("state", &state)
        .append_pair("code_challenge", &code_challenge)
        .append_pair("code_challenge_method", "S256");

    Ok((StatusCode::FOUND, [(header::LOCATION, auth_url.to_string())]).into_response())
}

/// Handles the OIDC callback, exchanges the code, issues an API key, and redirects to the SPA
/// with the token in the URL fragment (`/#oidc_token=...`) so it never hits server access logs.
pub async fn callback(mion: Section<Mion>, Query(query): Query<CallbackQuery>) -> laravel::Result<Response> {
    if !is_configured(&mion) {
        return Ok(ApiError::not_found("OIDC authentication is not enabled.").into_response());
    }

    if let Some(err) = query.error {
        return Ok(redirect_error(&err));
    }

    let (Some(code), Some(state)) = (
        query.code.as_deref().filter(|s| !s.is_empty()),
        query.state.as_deref().filter(|s| !s.is_empty()),
    ) else {
        return Ok(redirect_error("missing_code_or_state"));
    };

    let cache_key = format!("oidc_state:{state}");
    let Some(pending): Option<PendingOidcState> = laravel::cache::get(&cache_key).await? else {
        return Ok(redirect_error("invalid_or_expired_state"));
    };
    let _ = laravel::cache::forget(&cache_key).await;

    let doc = match fetch_discovery(&mion).await {
        Ok(d) => d,
        Err(err) => {
            tracing::warn!(error = %err, "OIDC discovery failed during callback");
            return Ok(redirect_error("discovery_failed"));
        }
    };

    let Some(userinfo_url) = doc.userinfo_endpoint.as_deref().filter(|s| !s.is_empty()) else {
        return Ok(redirect_error("missing_userinfo_endpoint"));
    };

    if ssrf::validate_outbound_url(&doc.token_endpoint, mion.allow_private_urls)
        .await
        .is_err()
        || ssrf::validate_outbound_url(userinfo_url, mion.allow_private_urls)
            .await
            .is_err()
    {
        return Ok(redirect_error("unsafe_oidc_endpoint"));
    }

    let Ok(client) = http::build_client(mion.allow_private_urls, OIDC_TIMEOUT, USER_AGENT) else {
        return Ok(redirect_error("http_client_error"));
    };

    let form_body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "authorization_code")
        .append_pair("code", code)
        .append_pair("redirect_uri", mion.oidc_redirect_uri.trim())
        .append_pair("client_id", mion.oidc_client_id.trim())
        .append_pair("client_secret", mion.oidc_client_secret.trim())
        .append_pair("code_verifier", &pending.code_verifier)
        .finish();

    let token_resp = client
        .post(&doc.token_endpoint)
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(form_body)
        .send()
        .await;

    let resp = match token_resp {
        Ok(resp) => resp,
        Err(err) => {
            tracing::warn!(error = %err, "OIDC token exchange request failed");
            return Ok(redirect_error("token_exchange_failed"));
        }
    };
    if !resp.status().is_success() {
        tracing::warn!(status = %resp.status(), "OIDC token exchange rejected");
        return Ok(redirect_error("token_exchange_rejected"));
    }
    let Ok(token_bytes) = http::read_limited_body(resp, MAX_OIDC_RESPONSE_BYTES, "OIDC token").await else {
        return Ok(redirect_error("invalid_token_response"));
    };
    let Ok(tokens) = serde_json::from_slice::<TokenResponse>(&token_bytes) else {
        return Ok(redirect_error("invalid_token_response"));
    };

    let ui_resp = match client.get(userinfo_url).bearer_auth(&tokens.access_token).send().await {
        Ok(resp) => resp,
        Err(err) => {
            tracing::warn!(error = %err, "OIDC userinfo request failed");
            return Ok(redirect_error("userinfo_failed"));
        }
    };
    if !ui_resp.status().is_success() {
        tracing::warn!(status = %ui_resp.status(), "OIDC userinfo request rejected");
        return Ok(redirect_error("userinfo_rejected"));
    }
    let Ok(ui_bytes) = http::read_limited_body(ui_resp, MAX_OIDC_RESPONSE_BYTES, "OIDC userinfo").await else {
        return Ok(redirect_error("invalid_userinfo"));
    };
    let Ok(info) = serde_json::from_slice::<UserInfo>(&ui_bytes) else {
        return Ok(redirect_error("invalid_userinfo"));
    };

    if info.email_verified == Some(false) {
        tracing::warn!("OIDC login rejected because email_verified is false");
        return Ok(redirect_error("email_not_verified"));
    }

    let Some(email) = info
        .email
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
    else {
        return Ok(redirect_error("missing_email_claim"));
    };

    let display_name = info
        .name
        .as_deref()
        .or(info.preferred_username.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&email)
        .to_string();

    let user = match User::first_where(User::email.eq(&email)).await? {
        Some(existing) => {
            if existing.is_disabled() {
                return Ok(redirect_error("account_disabled"));
            }
            existing
        }
        None => {
            if !mion.oidc_auto_register {
                return Ok(redirect_error("account_not_registered"));
            }
            let random_pw = Password::from(random_url_token(32));
            let password_hash = hash::make(&random_pw).await?;
            create!(User {
                name: &display_name,
                email: &email,
                password: password_hash,
                role: "user",
            })
            .await?
        }
    };

    let key_name = format!("SSO: {}", mion.oidc_provider_name.trim());
    let token = generate_token(API_KEY_PREFIX);
    let _api_key = create!(ApiKey {
        user_id: user.id,
        name: &key_name,
        key_prefix: &token.prefix,
        key_hash: &token.hash,
    })
    .await?;

    let location = "/#oidc_token=session";
    let response = (StatusCode::FOUND, [(header::LOCATION, location)]).into_response();
    Ok(crate::http::handlers::auth::with_auth_cookie(
        response,
        &token.plaintext,
        &mion,
    ))
}

async fn fetch_discovery(mion: &Mion) -> Result<DiscoveryDoc, String> {
    let base = mion.oidc_issuer_url.trim().trim_end_matches('/');
    let discovery_url = format!("{base}/.well-known/openid-configuration");
    ssrf::validate_outbound_url(&discovery_url, mion.allow_private_urls)
        .await
        .map_err(|e| e.to_string())?;

    let client = http::build_client(mion.allow_private_urls, OIDC_TIMEOUT, USER_AGENT).map_err(|e| e.to_string())?;

    let resp = client.get(&discovery_url).send().await.map_err(|err| {
        tracing::warn!(error = %err, "failed to reach OIDC discovery endpoint");
        "Failed to reach OIDC discovery endpoint.".to_string()
    })?;
    if !resp.status().is_success() {
        tracing::warn!(status = %resp.status(), "OIDC discovery endpoint returned non-success status");
        return Err("OIDC discovery endpoint returned an error.".to_string());
    }
    let bytes = http::read_limited_body(resp, MAX_OIDC_RESPONSE_BYTES, "OIDC discovery")
        .await
        .map_err(|err| {
            tracing::warn!(error = %err, "failed to read OIDC discovery response");
            "Failed to read OIDC discovery response.".to_string()
        })?;
    serde_json::from_slice::<DiscoveryDoc>(&bytes).map_err(|err| {
        tracing::warn!(error = %err, "invalid OIDC discovery JSON");
        "Invalid OIDC discovery JSON.".to_string()
    })
}

fn redirect_error(code: &str) -> Response {
    let location = format!("/#oidc_error={code}");
    (StatusCode::FOUND, [(header::LOCATION, location)]).into_response()
}

fn random_url_token(byte_len: usize) -> String {
    let mut bytes = vec![0u8; byte_len];
    rand::rng().fill_bytes(&mut bytes);
    base64url_encode(&bytes)
}

fn pkce_s256(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    base64url_encode(&digest)
}

fn base64url_encode(input: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i];
        let b1 = if i + 1 < input.len() { input[i + 1] } else { 0 };
        let b2 = if i + 2 < input.len() { input[i + 2] } else { 0 };
        out.push(ALPHABET[(b0 >> 2) as usize] as char);
        out.push(ALPHABET[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if i + 1 < input.len() {
            out.push(ALPHABET[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        }
        if i + 2 < input.len() {
            out.push(ALPHABET[(b2 & 0x3f) as usize] as char);
        }
        i += 3;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_s256_matches_rfc7636_vector() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(pkce_s256(verifier), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }
}
