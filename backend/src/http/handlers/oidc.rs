use std::time::Duration;

use laravel::config::Section;
use laravel::db;
use laravel::hash::{self, Password};
use laravel::http::{StatusCode, header};
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;
use url::Url;

use crate::config::mion::Mion;
use crate::models::{ApiKey, User};
use crate::services::oidc::{
    OidcIdentity, PendingOidcState, authorize_identity, discovery_issuer_matches, fetch_discovery, is_configured,
    pkce_s256, random_url_token,
};
use crate::support::api_error::ApiError;
use crate::support::auth::{API_KEY_PREFIX, generate_token};

const OIDC_STATE_TTL_SECS: u64 = 600;

#[laravel::query]
pub struct CallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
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
    if let Err(code) = discovery_issuer_matches(&mion, &doc) {
        return Ok(ApiError::new(StatusCode::BAD_GATEWAY, "OIDC_ERROR", code).into_response());
    }

    let state = random_url_token(24);
    let nonce = random_url_token(24);
    let code_verifier = random_url_token(32);
    let code_challenge = pkce_s256(&code_verifier);

    let cache_key = format!("oidc_state:{state}");
    let pending = PendingOidcState {
        code_verifier,
        nonce: nonce.clone(),
    };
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
        .append_pair("nonce", &nonce)
        .append_pair("code_challenge", &code_challenge)
        .append_pair("code_challenge_method", "S256");

    Ok((StatusCode::FOUND, [(header::LOCATION, auth_url.to_string())]).into_response())
}

/// Handles the OIDC callback, exchanges the code, verifies the ID token, and issues an API key.
/// Redirects to the SPA with the token in the URL fragment (`/#oidc_token=...`) so it never hits
/// server access logs.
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

    let identity = match authorize_identity(&mion, code, &pending.code_verifier, &pending.nonce).await {
        Ok(identity) => identity,
        Err(code) => return Ok(redirect_error(code)),
    };

    let user = match resolve_user(&mion, &identity).await? {
        Ok(user) => user,
        Err(code) => return Ok(redirect_error(code)),
    };

    let key_name = format!("SSO: {}", mion.oidc_provider_name.trim());
    let token = generate_token(API_KEY_PREFIX);
    db::transaction(async |_| {
        let mut existing = ApiKey::query()
            .filter(ApiKey::user_id.eq(user.id) & ApiKey::name.eq(&key_name))
            .order_by(ApiKey::id.desc())
            .get()
            .await?
            .into_iter();
        if let Some(mut primary) = existing.next() {
            update!(primary {
                key_prefix: &token.prefix,
                key_hash: &token.hash,
                revoked_at: None,
                expires_at: None,
                last_used_at: None
            })
            .await?;
            for extra in existing {
                ApiKey::query().filter(ApiKey::id.eq(extra.id)).delete().await?;
            }
            return Ok(());
        }
        create!(ApiKey {
            user_id: user.id,
            name: &key_name,
            key_prefix: &token.prefix,
            key_hash: &token.hash,
        })
        .await?;
        Ok(())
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

async fn resolve_user(mion: &Mion, identity: &OidcIdentity) -> laravel::Result<Result<User, &'static str>> {
    if let Some(existing) = User::first_where(User::oidc_sub.eq(&identity.sub)).await? {
        if existing.is_disabled() {
            return Ok(Err("account_disabled"));
        }
        return Ok(Ok(existing));
    }

    if !mion.oidc_auto_register {
        return Ok(Err("account_not_registered"));
    }
    let Some(email) = identity.email.as_deref() else {
        return Ok(Err("missing_email_claim"));
    };
    if User::first_where(User::email.eq(email)).await?.is_some() {
        return Ok(Err("account_not_linked"));
    }

    let random_pw = Password::from(random_url_token(32));
    let password_hash = hash::make(&random_pw).await?;
    let created = create!(User {
        name: &identity.name,
        email,
        password: password_hash,
        role: "user",
        oidc_sub: Some(identity.sub.as_str()),
    })
    .await;

    match created {
        Ok(user) => Ok(Ok(user)),
        Err(err) => {
            // Another callback may have created the same account between the lookup and insert.
            if let Some(existing) = User::first_where(User::oidc_sub.eq(&identity.sub)).await? {
                if existing.is_disabled() {
                    return Ok(Err("account_disabled"));
                }
                return Ok(Ok(existing));
            }
            if User::first_where(User::email.eq(email)).await?.is_some() {
                return Ok(Err("account_not_linked"));
            }
            Err(err)
        }
    }
}

fn redirect_error(code: &str) -> Response {
    let location = format!("/#oidc_error={code}");
    (StatusCode::FOUND, [(header::LOCATION, location)]).into_response()
}
