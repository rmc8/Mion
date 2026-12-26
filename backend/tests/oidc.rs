use std::sync::{Arc, Mutex};

use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use laravel::testing::prelude::*;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;

const TEST_PRIVATE_KEY: &str = include_str!("fixtures/oidc_test_key.pem");
const TEST_JWK: &str = include_str!("fixtures/oidc_test_jwk.json");

#[derive(Clone)]
struct ProviderState {
    issuer: String,
    nonce: Arc<Mutex<String>>,
    sub: Arc<Mutex<String>>,
    email: Arc<Mutex<String>>,
    now: Arc<Mutex<i64>>,
}

async fn spawn_provider() -> (ProviderState, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback listener should bind");
    let addr = listener.local_addr().expect("local addr");
    let issuer = format!("http://{addr}");
    let state = ProviderState {
        issuer: issuer.clone(),
        nonce: Arc::new(Mutex::new(String::new())),
        sub: Arc::new(Mutex::new("oidc-subject-1".to_string())),
        email: Arc::new(Mutex::new("oidc@example.test".to_string())),
        now: Arc::new(Mutex::new(chrono::Utc::now().timestamp())),
    };
    let shared = state.clone();
    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let state = shared.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 8192];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = request
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let (status, body) = match path {
                    "/.well-known/openid-configuration" => (
                        "200 OK",
                        json!({
                            "issuer": state.issuer,
                            "authorization_endpoint": format!("{}/authorize", state.issuer),
                            "token_endpoint": format!("{}/token", state.issuer),
                            "userinfo_endpoint": format!("{}/userinfo", state.issuer),
                            "jwks_uri": format!("{}/jwks", state.issuer),
                        })
                        .to_string(),
                    ),
                    "/jwks" => ("200 OK", format!(r#"{{"keys":[{}]}}"#, TEST_JWK.trim())),
                    "/token" => {
                        let nonce = state.nonce.lock().map(|value| value.clone()).unwrap_or_default();
                        let sub = state.sub.lock().map(|value| value.clone()).unwrap_or_default();
                        let email = state.email.lock().map(|value| value.clone()).unwrap_or_default();
                        let now = *state.now.lock().expect("now lock");
                        let mut header = Header::new(Algorithm::RS256);
                        header.kid = Some("test-key".to_string());
                        let key = EncodingKey::from_rsa_pem(TEST_PRIVATE_KEY.as_bytes()).expect("test key");
                        let id_token = encode(
                            &header,
                            &json!({
                                "iss": state.issuer,
                                "aud": "mion-client",
                                "sub": sub,
                                "nonce": nonce,
                                "email": email,
                                "email_verified": true,
                                "exp": now + 600,
                            }),
                            &key,
                        )
                        .expect("id token");
                        (
                            "200 OK",
                            json!({"access_token": "access-token", "token_type": "Bearer", "id_token": id_token})
                                .to_string(),
                        )
                    }
                    "/userinfo" => {
                        let sub = state.sub.lock().map(|value| value.clone()).unwrap_or_default();
                        let email = state.email.lock().map(|value| value.clone()).unwrap_or_default();
                        (
                            "200 OK",
                            json!({"sub": sub, "email": email, "email_verified": true, "name": "OIDC User"})
                                .to_string(),
                        )
                    }
                    _ => ("404 Not Found", "not found".to_string()),
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    });
    (state, handle)
}

fn oidc_app(state: &ProviderState, auto_register: bool) -> Application {
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("OIDC_ENABLED", "true")
        .with_env("OIDC_PROVIDER_NAME", "TestSSO")
        .with_env("OIDC_ISSUER_URL", &state.issuer)
        .with_env("OIDC_CLIENT_ID", "mion-client")
        .with_env("OIDC_CLIENT_SECRET", "mion-secret")
        .with_env("OIDC_REDIRECT_URI", "http://127.0.0.1:8123/api/v1/auth/oidc/callback")
        .with_env("OIDC_AUTO_REGISTER", if auto_register { "true" } else { "false" })
        .create()
}

async fn start_login(app: &Application, state: &ProviderState) -> String {
    let response = app.get("/api/v1/auth/oidc/login").await;
    assert_eq!(response.status().as_u16(), 302);
    let location = response
        .headers()
        .get("location")
        .and_then(|value| value.to_str().ok())
        .expect("login redirect location");
    let url = Url::parse(location).expect("valid authorization URL");
    let params: std::collections::HashMap<String, String> = url.query_pairs().into_owned().collect();
    let nonce = params.get("nonce").expect("nonce param").clone();
    assert!(!nonce.is_empty());
    assert_eq!(params.get("code_challenge_method").map(String::as_str), Some("S256"));
    *state.nonce.lock().expect("nonce lock") = nonce;
    params.get("state").cloned().expect("state param")
}

#[laravel::test]
async fn oidc_should_verify_id_token_and_bind_by_subject() {
    let (state, handle) = spawn_provider().await;
    let app = oidc_app(&state, true);

    let login_state = start_login(&app, &state).await;
    let response = app
        .get(format!("/api/v1/auth/oidc/callback?code=code-1&state={login_state}"))
        .await;
    assert_eq!(response.status().as_u16(), 302);
    assert_eq!(
        response.headers().get("location").and_then(|value| value.to_str().ok()),
        Some("/#oidc_token=session")
    );
    let cookie = response
        .headers()
        .get("set-cookie")
        .and_then(|value| value.to_str().ok())
        .expect("session cookie")
        .split(';')
        .next()
        .expect("cookie pair")
        .to_string();
    let me = app.get("/api/v1/auth/me").header("Cookie", &cookie).await;
    me.assert_ok();
    assert_eq!(me.json()["email"].as_str(), Some("oidc@example.test"));
    let keys = app.get("/api/v1/api-keys").header("Cookie", &cookie).await;
    keys.assert_ok();
    assert_eq!(
        keys.json()
            .as_array()
            .expect("keys")
            .iter()
            .filter(|key| key["name"].as_str().is_some_and(|name| name.starts_with("SSO:")))
            .count(),
        1
    );

    // A second login with the same subject but a different email keeps the same account.
    *state.email.lock().expect("email lock") = "changed@example.test".to_string();
    let login_state = start_login(&app, &state).await;
    let response = app
        .get(format!("/api/v1/auth/oidc/callback?code=code-2&state={login_state}"))
        .await;
    assert_eq!(response.status().as_u16(), 302);
    assert_eq!(
        response.headers().get("location").and_then(|value| value.to_str().ok()),
        Some("/#oidc_token=session")
    );
    let cookie = response
        .headers()
        .get("set-cookie")
        .and_then(|value| value.to_str().ok())
        .expect("session cookie")
        .split(';')
        .next()
        .expect("cookie pair")
        .to_string();
    let me = app.get("/api/v1/auth/me").header("Cookie", &cookie).await;
    me.assert_ok();
    assert_eq!(me.json()["email"].as_str(), Some("oidc@example.test"));
    let keys = app.get("/api/v1/api-keys").header("Cookie", &cookie).await;
    keys.assert_ok();
    let list = keys.json();
    let sso_keys: Vec<_> = list
        .as_array()
        .expect("keys")
        .iter()
        .filter(|key| key["name"].as_str().is_some_and(|name| name.starts_with("SSO:")))
        .collect();
    assert_eq!(sso_keys.len(), 1);
    assert!(sso_keys[0]["revoked_at"].is_null());

    handle.abort();
}

#[laravel::test]
async fn oidc_should_reject_nonce_mismatch_and_email_only_account_link() {
    let (state, handle) = spawn_provider().await;
    let app = oidc_app(&state, true);

    let login_state = start_login(&app, &state).await;
    *state.nonce.lock().expect("nonce lock") = "tampered-nonce".to_string();
    let response = app
        .get(format!("/api/v1/auth/oidc/callback?code=code-1&state={login_state}"))
        .await;
    assert_eq!(
        response.headers().get("location").and_then(|value| value.to_str().ok()),
        Some("/#oidc_error=invalid_id_token")
    );

    // A local account with the same email but no oidc_sub must not be taken over by email matching.
    let app = oidc_app(&state, true);
    let setup = app
        .post("/api/v1/setup")
        .json(json!({"name": "Local", "email": "oidc@example.test", "password": "StrongPassword123!"}))
        .await;
    setup.assert_status(201);
    let login_state = start_login(&app, &state).await;
    let response = app
        .get(format!("/api/v1/auth/oidc/callback?code=code-2&state={login_state}"))
        .await;
    assert_eq!(
        response.headers().get("location").and_then(|value| value.to_str().ok()),
        Some("/#oidc_error=account_not_linked")
    );

    handle.abort();
}
