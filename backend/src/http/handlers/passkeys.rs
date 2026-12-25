use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::config::mion::Mion;
use crate::http::handlers::auth::with_auth_cookie;
use crate::models::{ApiKey, PasskeyCredential, User};
use crate::support::api_error::ApiError;
use crate::support::auth::{API_KEY_PREFIX, app_secret, generate_token};
use crate::support::signed_token;

const CHALLENGE_TTL_SECS: u64 = 300;
const REGISTER_PURPOSE: &str = "passkey-register";
const LOGIN_PURPOSE: &str = "passkey-login";
const DEFAULT_DEVICE_NAME: &str = "Passkey";

// Fixed ASN.1 DER SubjectPublicKeyInfo prefix for uncompressed ECDSA P-256 keys (26 bytes).
const P256_SPKI_PREFIX: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce,
    0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

#[laravel::input]
#[validate(authenticated)]
pub struct RegisterPasskeyStartRequest {
    pub rp_id: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RegisterPasskeyFinishRequest {
    pub challenge_token: String,
    pub name: Option<String>,
    pub credential_id: String,
    pub public_key: String,
    pub client_data_json: String,
    pub transports: Option<Vec<String>>,
}

#[laravel::input]
#[validate(anyone)]
pub struct LoginPasskeyStartRequest {
    pub email: Option<String>,
    pub rp_id: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct LoginPasskeyFinishRequest {
    pub challenge_token: String,
    pub credential_id: String,
    pub authenticator_data: String,
    pub client_data_json: String,
    pub signature: String,
    pub device_name: Option<String>,
}

fn challenge_from_token(token: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(token.as_bytes()))
}

fn verify_key_from_encoded(encoded: &str) -> Option<VerifyingKey> {
    let bytes = URL_SAFE_NO_PAD.decode(encoded.trim()).ok()?;
    let sec1 = if bytes.len() == 65 && bytes[0] == 0x04 {
        &bytes[..]
    } else if bytes.len() == P256_SPKI_PREFIX.len() + 65 && bytes.starts_with(&P256_SPKI_PREFIX) {
        &bytes[P256_SPKI_PREFIX.len()..]
    } else {
        return None;
    };
    VerifyingKey::from_sec1_bytes(sec1).ok()
}

fn verify_client_data(client_data_b64: &str, expected_type: &str, expected_challenge: &str) -> Result<Vec<u8>, String> {
    let bytes = URL_SAFE_NO_PAD
        .decode(client_data_b64.trim())
        .map_err(|_| "Invalid clientDataJSON encoding.".to_string())?;
    let parsed: Value = serde_json::from_slice(&bytes).map_err(|_| "Invalid clientDataJSON payload.".to_string())?;
    let kind = parsed.get("type").and_then(Value::as_str).unwrap_or("");
    if kind != expected_type {
        return Err(format!("Unexpected WebAuthn clientDataJSON type: {kind}"));
    }
    let challenge = parsed.get("challenge").and_then(Value::as_str).unwrap_or("");
    if challenge != expected_challenge {
        return Err("WebAuthn challenge mismatch.".to_string());
    }
    Ok(bytes)
}

fn parse_signature(bytes: &[u8]) -> Option<Signature> {
    if bytes.len() == 64 {
        Signature::from_slice(bytes).ok()
    } else {
        Signature::from_der(bytes).ok()
    }
}

fn passkey_json(cred: &PasskeyCredential) -> Value {
    let transports: Vec<String> = cred
        .transports
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default();
    json!({
        "id": cred.id,
        "name": cred.name,
        "credential_id": cred.credential_id,
        "sign_count": cred.sign_count,
        "transports": transports,
        "last_used_at": cred.last_used_at.map(laravel::time::Timestamp::as_second),
        "created_at": cred.created_at.as_second(),
    })
}

/// `GET /api/v1/auth/passkeys` — lists registered passkeys for the current user.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let creds = PasskeyCredential::query()
        .filter(PasskeyCredential::user_id.eq(user.id))
        .order_by(PasskeyCredential::created_at.desc())
        .get()
        .await?;
    let payload: Vec<Value> = creds.iter().map(passkey_json).collect();
    Ok(Json(payload).into_response())
}

/// `POST /api/v1/auth/passkeys/register/start` — issues WebAuthn registration options.
pub async fn register_start(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<RegisterPasskeyStartRequest>,
) -> laravel::Result<Response> {
    let Some(secret) = app_secret() else {
        return Ok(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "APP_KEY_MISSING",
            "APP_KEY is not configured.",
        )
        .into_response());
    };
    let now = signed_token::now_unix_seconds();
    let challenge_token = signed_token::issue(&secret, REGISTER_PURPOSE, user.id, None, CHALLENGE_TTL_SECS, now);
    let challenge = challenge_from_token(&challenge_token);

    let existing = PasskeyCredential::query()
        .filter(PasskeyCredential::user_id.eq(user.id))
        .get()
        .await?;
    let exclude_credentials: Vec<Value> = existing
        .iter()
        .map(|cred| {
            json!({
                "type": "public-key",
                "id": cred.credential_id,
            })
        })
        .collect();

    let mut public_key = json!({
        "challenge": challenge,
        "rp": { "name": "Mion" },
        "user": {
            "id": URL_SAFE_NO_PAD.encode(user.id.to_be_bytes()),
            "name": user.email,
            "displayName": user.name,
        },
        "pubKeyCredParams": [
            { "type": "public-key", "alg": -7 }
        ],
        "timeout": CHALLENGE_TTL_SECS * 1000,
        "attestation": "none",
        "excludeCredentials": exclude_credentials,
        "authenticatorSelection": {
            "residentKey": "preferred",
            "userVerification": "preferred",
        },
    });
    if let Some(rp_id) = input.rp_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        public_key["rp"]["id"] = json!(rp_id);
    }

    Ok(Json(json!({
        "challenge_token": challenge_token,
        "public_key": public_key,
    }))
    .into_response())
}

/// `POST /api/v1/auth/passkeys/register/finish` — persists a newly registered ES256 passkey.
pub async fn register_finish(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<RegisterPasskeyFinishRequest>,
) -> laravel::Result<Response> {
    let Some(secret) = app_secret() else {
        return Ok(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "APP_KEY_MISSING",
            "APP_KEY is not configured.",
        )
        .into_response());
    };
    let now = signed_token::now_unix_seconds();
    let Some(claims) = signed_token::verify(&secret, REGISTER_PURPOSE, &input.challenge_token, now) else {
        return Ok(ApiError::bad_request("Invalid or expired passkey challenge.").into_response());
    };
    if claims.user_id != user.id {
        return Ok(ApiError::forbidden("Passkey challenge does not match the current user.").into_response());
    }

    let expected_challenge = challenge_from_token(&input.challenge_token);
    if let Err(err) = verify_client_data(&input.client_data_json, "webauthn.create", &expected_challenge) {
        return Ok(ApiError::bad_request(err).into_response());
    }
    if verify_key_from_encoded(&input.public_key).is_none() {
        return Ok(ApiError::bad_request(
            "Only uncompressed or SPKI DER ECDSA P-256 (ES256) public keys are supported.",
        )
        .into_response());
    }

    let credential_id = input.credential_id.trim();
    if credential_id.is_empty() {
        return Ok(ApiError::bad_request("credential_id is required.").into_response());
    }
    if PasskeyCredential::first_where(PasskeyCredential::credential_id.eq(credential_id))
        .await?
        .is_some()
    {
        return Ok(ApiError::conflict("This passkey is already registered.").into_response());
    }

    let name = input
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_DEVICE_NAME);
    let transports = input
        .transports
        .as_ref()
        .and_then(|list| serde_json::to_string(list).ok());

    let cred = create!(PasskeyCredential {
        user_id: user.id,
        name,
        credential_id,
        public_key_cose: input.public_key.trim(),
        sign_count: 0i64,
        transports,
    })
    .await?;

    Ok((StatusCode::CREATED, Json(passkey_json(&cred))).into_response())
}

/// `DELETE /api/v1/auth/passkeys/{id}` — removes an owned passkey credential.
pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(cred) =
        PasskeyCredential::first_where(PasskeyCredential::id.eq(id) & PasskeyCredential::user_id.eq(user.id)).await?
    else {
        return Ok(ApiError::not_found("Passkey not found.").into_response());
    };
    cred.delete().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `POST /api/v1/auth/passkeys/login/start` — issues WebAuthn authentication options.
pub async fn login_start(Valid(input): Valid<LoginPasskeyStartRequest>) -> laravel::Result<Response> {
    let Some(secret) = app_secret() else {
        return Ok(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "APP_KEY_MISSING",
            "APP_KEY is not configured.",
        )
        .into_response());
    };
    let now = signed_token::now_unix_seconds();
    let challenge_token = signed_token::issue(&secret, LOGIN_PURPOSE, 0, None, CHALLENGE_TTL_SECS, now);
    let challenge = challenge_from_token(&challenge_token);

    let mut allow_credentials: Vec<Value> = Vec::new();
    if let Some(email) = input.email.as_deref().map(str::trim).filter(|s| !s.is_empty())
        && let Some(user) = User::first_where(User::email.eq(&email.to_ascii_lowercase())).await?
    {
        let creds = PasskeyCredential::query()
            .filter(PasskeyCredential::user_id.eq(user.id))
            .get()
            .await?;
        for cred in creds {
            allow_credentials.push(json!({
                "type": "public-key",
                "id": cred.credential_id,
            }));
        }
    }

    let mut public_key = json!({
        "challenge": challenge,
        "timeout": CHALLENGE_TTL_SECS * 1000,
        "userVerification": "preferred",
    });
    if !allow_credentials.is_empty() {
        public_key["allowCredentials"] = json!(allow_credentials);
    }
    if let Some(rp_id) = input.rp_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        public_key["rpId"] = json!(rp_id);
    }

    Ok(Json(json!({
        "challenge_token": challenge_token,
        "public_key": public_key,
    }))
    .into_response())
}

/// `POST /api/v1/auth/passkeys/login/finish` — verifies an ES256 WebAuthn assertion and issues a session key.
pub async fn login_finish(
    mion: Section<Mion>,
    Valid(input): Valid<LoginPasskeyFinishRequest>,
) -> laravel::Result<Response> {
    let Some(secret) = app_secret() else {
        return Ok(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "APP_KEY_MISSING",
            "APP_KEY is not configured.",
        )
        .into_response());
    };
    let now = signed_token::now_unix_seconds();
    if signed_token::verify(&secret, LOGIN_PURPOSE, &input.challenge_token, now).is_none() {
        return Ok(ApiError::unauthorized("Invalid or expired passkey challenge.").into_response());
    }

    let expected_challenge = challenge_from_token(&input.challenge_token);
    let client_data_bytes = match verify_client_data(&input.client_data_json, "webauthn.get", &expected_challenge) {
        Ok(bytes) => bytes,
        Err(err) => return Ok(ApiError::unauthorized(err).into_response()),
    };

    let Some(mut cred) =
        PasskeyCredential::first_where(PasskeyCredential::credential_id.eq(input.credential_id.trim())).await?
    else {
        return Ok(ApiError::unauthorized("Unknown passkey credential.").into_response());
    };
    let Some(verify_key) = verify_key_from_encoded(&cred.public_key_cose) else {
        return Ok(ApiError::unauthorized("Stored passkey public key is invalid.").into_response());
    };

    let auth_data = match URL_SAFE_NO_PAD.decode(input.authenticator_data.trim()) {
        Ok(bytes) if bytes.len() >= 37 => bytes,
        _ => return Ok(ApiError::unauthorized("Invalid authenticatorData.").into_response()),
    };
    let flags = auth_data[32];
    // Bit 0 (0x01) is User Present (UP).
    if flags & 0x01 == 0 {
        return Ok(ApiError::unauthorized("Passkey user presence check failed.").into_response());
    }
    let incoming_count = i64::from(u32::from_be_bytes([
        auth_data[33],
        auth_data[34],
        auth_data[35],
        auth_data[36],
    ]));
    if cred.sign_count > 0 && incoming_count > 0 && incoming_count <= cred.sign_count {
        return Ok(ApiError::unauthorized("Passkey sign count validation failed.").into_response());
    }

    let sig_bytes = match URL_SAFE_NO_PAD.decode(input.signature.trim()) {
        Ok(bytes) => bytes,
        Err(_) => return Ok(ApiError::unauthorized("Invalid passkey signature encoding.").into_response()),
    };
    let Some(signature) = parse_signature(&sig_bytes) else {
        return Ok(ApiError::unauthorized("Invalid passkey signature format.").into_response());
    };

    let client_data_hash = Sha256::digest(&client_data_bytes);
    let mut signed_data = Vec::with_capacity(auth_data.len() + client_data_hash.len());
    signed_data.extend_from_slice(&auth_data);
    signed_data.extend_from_slice(&client_data_hash);

    if verify_key.verify(&signed_data, &signature).is_err() {
        return Ok(ApiError::unauthorized("Passkey signature verification failed.").into_response());
    }

    let Some(user) = User::find(cred.user_id).await? else {
        return Ok(ApiError::unauthorized("User account not found.").into_response());
    };
    if user.is_disabled() {
        return Ok(ApiError::forbidden("This account is disabled.").into_response());
    }

    let next_count = cred.sign_count.max(incoming_count);
    update!(cred {
        sign_count: next_count,
        last_used_at: Some(laravel::now()),
    })
    .await?;

    let device_name = input
        .device_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(&cred.name);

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

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::SigningKey;
    use p256::ecdsa::signature::Signer;

    #[test]
    fn verifies_es256_spki_and_raw_sec1_keys() {
        let mut seed = [7u8; 32];
        seed[0] = 42;
        let signing = SigningKey::from_slice(&seed).expect("signing key");
        let verifying = signing.verifying_key();
        let point = verifying.to_encoded_point(false);
        let raw_encoded = URL_SAFE_NO_PAD.encode(point.as_bytes());
        assert!(verify_key_from_encoded(&raw_encoded).is_some());

        let mut spki = Vec::with_capacity(P256_SPKI_PREFIX.len() + point.as_bytes().len());
        spki.extend_from_slice(&P256_SPKI_PREFIX);
        spki.extend_from_slice(point.as_bytes());
        let spki_encoded = URL_SAFE_NO_PAD.encode(&spki);
        let decoded = verify_key_from_encoded(&spki_encoded).expect("spki key");

        let msg = b"authdata||clientdatahash";
        let sig: Signature = signing.sign(msg);
        let der = sig.to_der();
        let parsed = parse_signature(der.as_bytes()).expect("der sig");
        assert!(decoded.verify(msg, &parsed).is_ok());
    }
}
