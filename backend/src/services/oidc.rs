use std::collections::HashSet;
use std::time::Duration;

use jsonwebtoken::jwk::{AlgorithmParameters, Jwk, JwkSet};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use rand::Rng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::mion::Mion;
use crate::support::{http, ssrf};

const OIDC_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_OIDC_RESPONSE_BYTES: usize = 1024 * 1024;
const CLOCK_SKEW_SECS: u64 = 60;
const USER_AGENT: &str = "Mion/0.1 (+https://github.com/rmc8/Mion)";

#[derive(Debug, Deserialize)]
pub(crate) struct DiscoveryDoc {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub jwks_uri: String,
    pub userinfo_endpoint: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct PendingOidcState {
    pub code_verifier: String,
    pub nonce: String,
}

#[derive(Debug)]
pub(crate) struct OidcIdentity {
    pub sub: String,
    pub email: Option<String>,
    pub name: String,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    id_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IdTokenClaims {
    sub: String,
    #[serde(default)]
    nonce: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    email_verified: Option<bool>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    preferred_username: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UserInfo {
    #[serde(default)]
    sub: Option<String>,
    email: Option<String>,
    email_verified: Option<bool>,
    name: Option<String>,
    preferred_username: Option<String>,
}

#[must_use]
pub(crate) fn is_configured(mion: &Mion) -> bool {
    mion.oidc_enabled
        && !mion.oidc_issuer_url.trim().is_empty()
        && !mion.oidc_client_id.trim().is_empty()
        && !mion.oidc_client_secret.trim().is_empty()
        && !mion.oidc_redirect_uri.trim().is_empty()
}

/// Completes the token exchange, ID token validation, userinfo lookup, and identity
/// checks for an authorization code callback.
///
/// Returns a stable error code suitable for `/#oidc_error=<code>` redirects.
pub(crate) async fn authorize_identity(
    mion: &Mion,
    code: &str,
    code_verifier: &str,
    expected_nonce: &str,
) -> Result<OidcIdentity, &'static str> {
    let doc = fetch_discovery(mion).await.map_err(|err| {
        tracing::warn!(error = %err, "OIDC discovery failed during callback");
        "discovery_failed"
    })?;
    if discovery_issuer_matches(mion, &doc).is_err() {
        return Err("issuer_mismatch");
    }

    let Some(userinfo_url) = doc.userinfo_endpoint.as_deref().filter(|s| !s.is_empty()) else {
        return Err("missing_userinfo_endpoint");
    };
    validate_callback_endpoints(mion, &doc, userinfo_url)
        .await
        .map_err(|err| {
            tracing::warn!(error = %err, "OIDC endpoint rejected by SSRF guard");
            "unsafe_oidc_endpoint"
        })?;

    let client = http::build_client(mion.allow_private_urls, OIDC_TIMEOUT, USER_AGENT).map_err(|err| {
        tracing::warn!(error = %err, "failed to build OIDC HTTP client");
        "http_client_error"
    })?;

    let tokens = exchange_code(&client, mion, &doc, code, code_verifier).await?;
    let Some(id_token) = tokens.id_token.as_deref().filter(|value| !value.trim().is_empty()) else {
        return Err("missing_id_token");
    };

    let jwks = fetch_jwks(&client, &doc.jwks_uri).await.map_err(|err| {
        tracing::warn!(error = %err, "OIDC JWKS fetch failed");
        "jwks_failed"
    })?;
    let claims =
        validate_id_token(id_token, &jwks, &doc.issuer, mion.oidc_client_id.trim(), expected_nonce).map_err(|err| {
            tracing::warn!(error = %err, "OIDC ID token validation failed");
            "invalid_id_token"
        })?;

    let info = fetch_userinfo(&client, userinfo_url, &tokens.access_token).await?;
    resolve_identity(&claims, &info)
}

pub(crate) fn discovery_issuer_matches(mion: &Mion, doc: &DiscoveryDoc) -> Result<(), String> {
    let configured = mion.oidc_issuer_url.trim().trim_end_matches('/');
    let discovered = doc.issuer.trim().trim_end_matches('/');
    if discovered.is_empty() || discovered != configured {
        return Err("OIDC discovery issuer does not match OIDC_ISSUER_URL.".to_string());
    }
    Ok(())
}

pub(crate) async fn fetch_discovery(mion: &Mion) -> Result<DiscoveryDoc, String> {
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

#[must_use]
pub(crate) fn random_url_token(byte_len: usize) -> String {
    let mut bytes = vec![0u8; byte_len];
    rand::rng().fill_bytes(&mut bytes);
    base64url_encode(&bytes)
}

#[must_use]
pub(crate) fn pkce_s256(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    base64url_encode(&digest)
}

async fn validate_callback_endpoints(
    mion: &Mion,
    doc: &DiscoveryDoc,
    userinfo_url: &str,
) -> Result<(), ssrf::SsrfError> {
    for endpoint in [doc.token_endpoint.as_str(), userinfo_url, doc.jwks_uri.as_str()] {
        ssrf::validate_outbound_url(endpoint, mion.allow_private_urls).await?;
    }
    Ok(())
}

async fn exchange_code(
    client: &reqwest::Client,
    mion: &Mion,
    doc: &DiscoveryDoc,
    code: &str,
    code_verifier: &str,
) -> Result<TokenResponse, &'static str> {
    let form_body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "authorization_code")
        .append_pair("code", code)
        .append_pair("redirect_uri", mion.oidc_redirect_uri.trim())
        .append_pair("client_id", mion.oidc_client_id.trim())
        .append_pair("client_secret", mion.oidc_client_secret.trim())
        .append_pair("code_verifier", code_verifier)
        .finish();

    let resp = client
        .post(&doc.token_endpoint)
        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(form_body)
        .send()
        .await
        .map_err(|err| {
            tracing::warn!(error = %err, "OIDC token exchange request failed");
            "token_exchange_failed"
        })?;
    if !resp.status().is_success() {
        tracing::warn!(status = %resp.status(), "OIDC token exchange rejected");
        return Err("token_exchange_rejected");
    }
    let bytes = http::read_limited_body(resp, MAX_OIDC_RESPONSE_BYTES, "OIDC token")
        .await
        .map_err(|_| "invalid_token_response")?;
    serde_json::from_slice(&bytes).map_err(|_| "invalid_token_response")
}

async fn fetch_userinfo(
    client: &reqwest::Client,
    userinfo_url: &str,
    access_token: &str,
) -> Result<UserInfo, &'static str> {
    let resp = client
        .get(userinfo_url)
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|err| {
            tracing::warn!(error = %err, "OIDC userinfo request failed");
            "userinfo_failed"
        })?;
    if !resp.status().is_success() {
        tracing::warn!(status = %resp.status(), "OIDC userinfo request rejected");
        return Err("userinfo_rejected");
    }
    let bytes = http::read_limited_body(resp, MAX_OIDC_RESPONSE_BYTES, "OIDC userinfo")
        .await
        .map_err(|_| "invalid_userinfo")?;
    serde_json::from_slice(&bytes).map_err(|_| "invalid_userinfo")
}

async fn fetch_jwks(client: &reqwest::Client, jwks_uri: &str) -> Result<JwkSet, String> {
    let resp = client
        .get(jwks_uri)
        .send()
        .await
        .map_err(|err| format!("failed to fetch JWKS: {err}"))?;
    if !resp.status().is_success() {
        return Err(format!("JWKS endpoint returned HTTP {}", resp.status().as_u16()));
    }
    let bytes = http::read_limited_body(resp, MAX_OIDC_RESPONSE_BYTES, "OIDC JWKS")
        .await
        .map_err(|err| format!("failed to read JWKS: {err}"))?;
    serde_json::from_slice::<JwkSet>(&bytes).map_err(|err| format!("invalid JWKS: {err}"))
}

fn resolve_identity(claims: &IdTokenClaims, info: &UserInfo) -> Result<OidcIdentity, &'static str> {
    let sub = claims.sub.trim();
    if sub.is_empty() {
        return Err("missing_sub_claim");
    }
    if let Some(userinfo_sub) = info.sub.as_deref().map(str::trim).filter(|value| !value.is_empty())
        && userinfo_sub != sub
    {
        return Err("subject_mismatch");
    }

    let email_verified = info.email_verified.or(claims.email_verified);
    if email_verified == Some(false) {
        tracing::warn!("OIDC login rejected because email_verified is false");
        return Err("email_not_verified");
    }

    let email = claims
        .email
        .as_deref()
        .or(info.email.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);

    let name = info
        .name
        .as_deref()
        .or(info.preferred_username.as_deref())
        .or(claims.name.as_deref())
        .or(claims.preferred_username.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| email.clone().unwrap_or_else(|| sub.to_string()));

    Ok(OidcIdentity {
        sub: sub.to_string(),
        email,
        name,
    })
}

fn allowed_algorithm(alg: Algorithm) -> bool {
    matches!(
        alg,
        Algorithm::RS256
            | Algorithm::RS384
            | Algorithm::RS512
            | Algorithm::PS256
            | Algorithm::PS384
            | Algorithm::PS512
            | Algorithm::ES256
            | Algorithm::ES384
            | Algorithm::EdDSA
    )
}

fn jwk_matches_algorithm(jwk: &Jwk, alg: Algorithm) -> bool {
    match alg {
        Algorithm::RS256
        | Algorithm::RS384
        | Algorithm::RS512
        | Algorithm::PS256
        | Algorithm::PS384
        | Algorithm::PS512 => matches!(jwk.algorithm, AlgorithmParameters::RSA(_)),
        Algorithm::ES256 | Algorithm::ES384 => matches!(jwk.algorithm, AlgorithmParameters::EllipticCurve(_)),
        Algorithm::EdDSA => matches!(jwk.algorithm, AlgorithmParameters::OctetKeyPair(_)),
        _ => false,
    }
}

fn validate_id_token(
    token: &str,
    jwks: &JwkSet,
    issuer: &str,
    client_id: &str,
    expected_nonce: &str,
) -> Result<IdTokenClaims, String> {
    let header = decode_header(token).map_err(|err| format!("invalid header: {err}"))?;
    if !allowed_algorithm(header.alg) {
        return Err(format!("unsupported alg: {:?}", header.alg));
    }
    let jwk = match header.kid.as_deref() {
        Some(kid) => jwks
            .find(kid)
            .filter(|jwk| jwk_matches_algorithm(jwk, header.alg))
            .ok_or_else(|| format!("no matching JWK for kid {kid}"))?,
        None => jwks
            .keys
            .iter()
            .find(|jwk| jwk_matches_algorithm(jwk, header.alg))
            .ok_or_else(|| "no matching JWK for algorithm".to_string())?,
    };
    let key = DecodingKey::from_jwk(jwk).map_err(|err| format!("invalid JWK: {err}"))?;

    let mut validation = Validation::new(header.alg);
    validation.leeway = CLOCK_SKEW_SECS;
    validation.validate_exp = true;
    validation.validate_nbf = true;
    validation.validate_aud = true;
    validation.required_spec_claims = HashSet::from([
        "exp".to_string(),
        "iss".to_string(),
        "aud".to_string(),
        "sub".to_string(),
    ]);
    validation.set_issuer(&[issuer]);
    validation.set_audience(&[client_id]);

    let data = decode::<IdTokenClaims>(token, &key, &validation).map_err(|err| format!("{err}"))?;
    let claims = data.claims;
    match claims.nonce.as_deref() {
        Some(nonce) if nonce == expected_nonce => {}
        _ => return Err("nonce mismatch".to_string()),
    }
    Ok(claims)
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
    use serde_json::json;

    const TEST_PRIVATE_KEY: &str = include_str!("../../tests/fixtures/oidc_test_key.pem");
    const TEST_JWK: &str = include_str!("../../tests/fixtures/oidc_test_jwk.json");

    fn test_jwks() -> JwkSet {
        serde_json::from_str(&format!(r#"{{"keys":[{}]}}"#, TEST_JWK.trim())).expect("valid JWKS")
    }

    fn signed_token(claims: &serde_json::Value) -> String {
        let mut header = jsonwebtoken::Header::new(Algorithm::RS256);
        header.kid = Some("test-key".to_string());
        let key = jsonwebtoken::EncodingKey::from_rsa_pem(TEST_PRIVATE_KEY.as_bytes()).expect("test key");
        jsonwebtoken::encode(&header, claims, &key).expect("signed token")
    }

    fn valid_claims(nonce: &str) -> serde_json::Value {
        json!({
            "sub": "user-123",
            "iss": "https://idp.example.test",
            "aud": "mion-client",
            "exp": chrono::Utc::now().timestamp() + 600,
            "nonce": nonce,
            "email": "oidc@example.test",
            "email_verified": true,
        })
    }

    #[test]
    fn pkce_s256_matches_rfc7636_vector() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(pkce_s256(verifier), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn allowed_algorithms_exclude_symmetric() {
        assert!(allowed_algorithm(Algorithm::RS256));
        assert!(allowed_algorithm(Algorithm::ES256));
        assert!(!allowed_algorithm(Algorithm::HS256));
    }

    #[test]
    fn validate_id_token_accepts_valid_claims() {
        let token = signed_token(&valid_claims("nonce-1"));
        let claims = validate_id_token(
            &token,
            &test_jwks(),
            "https://idp.example.test",
            "mion-client",
            "nonce-1",
        )
        .expect("valid token");
        assert_eq!(claims.sub, "user-123");
    }

    #[test]
    fn validate_id_token_rejects_bad_nonce_issuer_audience_and_expiry() {
        let jwks = test_jwks();
        let token = signed_token(&valid_claims("nonce-1"));
        assert!(validate_id_token(&token, &jwks, "https://idp.example.test", "mion-client", "nonce-2").is_err());

        let wrong_issuer = signed_token(&json!({
            "sub": "user-123", "iss": "https://evil.example.test", "aud": "mion-client",
            "exp": chrono::Utc::now().timestamp() + 600, "nonce": "nonce-1"
        }));
        assert!(
            validate_id_token(
                &wrong_issuer,
                &jwks,
                "https://idp.example.test",
                "mion-client",
                "nonce-1"
            )
            .is_err()
        );

        let wrong_audience = signed_token(&json!({
            "sub": "user-123", "iss": "https://idp.example.test", "aud": "other-client",
            "exp": chrono::Utc::now().timestamp() + 600, "nonce": "nonce-1"
        }));
        assert!(
            validate_id_token(
                &wrong_audience,
                &jwks,
                "https://idp.example.test",
                "mion-client",
                "nonce-1"
            )
            .is_err()
        );

        let expired = signed_token(&json!({
            "sub": "user-123", "iss": "https://idp.example.test", "aud": "mion-client",
            "exp": chrono::Utc::now().timestamp() - 600, "nonce": "nonce-1"
        }));
        assert!(validate_id_token(&expired, &jwks, "https://idp.example.test", "mion-client", "nonce-1").is_err());
    }

    #[test]
    fn validate_id_token_rejects_unknown_kid() {
        let mut header = jsonwebtoken::Header::new(Algorithm::RS256);
        header.kid = Some("unknown".to_string());
        let key = jsonwebtoken::EncodingKey::from_rsa_pem(TEST_PRIVATE_KEY.as_bytes()).expect("test key");
        let token = jsonwebtoken::encode(&header, &valid_claims("nonce-1"), &key).expect("signed token");
        assert!(
            validate_id_token(
                &token,
                &test_jwks(),
                "https://idp.example.test",
                "mion-client",
                "nonce-1"
            )
            .is_err()
        );
    }
}
