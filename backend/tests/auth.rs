use app::models::{ApiKey, User};
use app::support::auth::{API_KEY_PREFIX, generate_token};
use app::support::totp;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

async fn run_initial_setup(app: &Application) -> (u64, String) {
    let response = app
        .post("/api/v1/setup")
        .json(json!({
            "name": "Admin",
            "email": "admin@example.com",
            "password": "StrongPassword123!"
        }))
        .await;

    response.assert_status(201);
    let body = response.json();
    let key_id = body["api_key"]["id"].as_u64().expect("api_key.id should be returned");
    let key = body["plaintext_key"]
        .as_str()
        .expect("plaintext_key should be returned on setup")
        .to_string();
    (key_id, key)
}

async fn create_regular_user_key() -> String {
    let user = User::factory().create().await.expect("factory user should be created");
    let token = generate_token(API_KEY_PREFIX);
    create!(ApiKey {
        user_id: user.id,
        name: "Regular Phone",
        key_prefix: &token.prefix,
        key_hash: &token.hash,
    })
    .await
    .expect("regular user api key should be created");

    token.plaintext
}

#[laravel::test]
async fn setup_should_create_first_admin_and_reject_second_attempt(app: Application) {
    app.get("/api/v1/setup/status")
        .await
        .assert_ok()
        .assert_json(json!({ "needs_setup": true }));

    let (_key_id, _key) = run_initial_setup(&app).await;

    app.get("/api/v1/setup/status")
        .await
        .assert_ok()
        .assert_json(json!({ "needs_setup": false }));

    app.post("/api/v1/setup")
        .json(json!({
            "name": "Other",
            "email": "other@example.com",
            "password": "StrongPassword123!"
        }))
        .await
        .assert_status(409);
}

#[laravel::test]
async fn auth_me_should_accept_bearer_and_x_api_key_and_reject_revoked(app: Application) {
    let (_key_id, key) = run_initial_setup(&app).await;

    app.get("/api/v1/auth/me").await.assert_status(401);

    app.get("/api/v1/auth/me")
        .header("Authorization", format!("Bearer {key}"))
        .await
        .assert_ok();

    app.get("/api/v1/auth/me").header("X-API-Key", &key).await.assert_ok();

    let created = app
        .post("/api/v1/api-keys")
        .header("X-API-Key", &key)
        .json(json!({ "name": "Phone" }))
        .await;
    created.assert_status(201);
    let body = created.json();
    let phone_key = body["plaintext_key"].as_str().expect("plaintext_key").to_string();
    let phone_id = body["api_key"]["id"].as_u64().expect("api_key.id");

    assert!(body["api_key"].get("key_hash").is_none());

    app.get("/api/v1/auth/me")
        .header("X-API-Key", &phone_key)
        .await
        .assert_ok();

    app.delete(format!("/api/v1/api-keys/{phone_id}"))
        .header("X-API-Key", &key)
        .await
        .assert_status(204);

    app.get("/api/v1/auth/me")
        .header("X-API-Key", &phone_key)
        .await
        .assert_status(401);
}

#[laravel::test]
async fn login_should_issue_token_for_valid_credentials_and_reject_invalid(app: Application) {
    let (_admin_key_id, _admin_key) = run_initial_setup(&app).await;

    app.post("/api/v1/auth/login")
        .json(json!({
            "email": "admin@example.com",
            "password": "WrongPassword!"
        }))
        .await
        .assert_status(401);

    let login = app
        .post("/api/v1/auth/login")
        .json(json!({
            "email": "admin@example.com",
            "password": "StrongPassword123!",
            "device_name": "Web Browser"
        }))
        .await;
    login.assert_ok();
    let token = login.json()["plaintext_key"]
        .as_str()
        .expect("plaintext_key")
        .to_string();

    app.get("/api/v1/auth/me")
        .header("Authorization", format!("Bearer {token}"))
        .await
        .assert_ok();
}

#[laravel::test]
async fn update_password_should_revoke_previous_api_keys_and_issue_new_key(app: Application) {
    let (_admin_key_id, old_key) = run_initial_setup(&app).await;

    let response = app
        .patch("/api/v1/auth/password")
        .header("X-API-Key", &old_key)
        .json(json!({
            "current_password": "StrongPassword123!",
            "new_password": "NewStrongPassword456!"
        }))
        .await;
    response.assert_ok();
    let new_key = response.json()["plaintext_key"]
        .as_str()
        .expect("new plaintext_key should be returned")
        .to_string();

    app.get("/api/v1/auth/me")
        .header("X-API-Key", &old_key)
        .await
        .assert_status(401);

    app.get("/api/v1/auth/me")
        .header("X-API-Key", &new_key)
        .await
        .assert_ok();
}

#[laravel::test]
async fn invite_creation_should_require_admin_and_foreign_key_revoke_should_return_404(app: Application) {
    let (admin_key_id, admin_key) = run_initial_setup(&app).await;
    let regular_key = create_regular_user_key().await;

    let invite = app
        .post("/api/v1/invites")
        .header("X-API-Key", &admin_key)
        .json(json!({ "role": "user", "expires_in_hours": 24 }))
        .await;
    invite.assert_status(201);
    assert!(invite.json()["invite"].get("code_hash").is_none());

    app.post("/api/v1/invites")
        .header("X-API-Key", &regular_key)
        .json(json!({ "role": "user", "expires_in_hours": 24 }))
        .await
        .assert_status(403);

    app.delete(format!("/api/v1/api-keys/{admin_key_id}"))
        .header("X-API-Key", &regular_key)
        .await
        .assert_status(404);

    app.get("/api/v1/auth/me")
        .header("X-API-Key", &admin_key)
        .await
        .assert_ok();
}

#[laravel::test]
async fn login_cookie_and_mfa_should_work(app: Application) {
    let setup = app
        .post("/api/v1/setup")
        .json(json!({
            "name": "Admin",
            "email": "admin@example.com",
            "password": "StrongPassword123!"
        }))
        .await;
    setup.assert_status(201);
    let key = setup.json()["plaintext_key"].as_str().expect("key").to_string();
    let set_cookie = setup.header("set-cookie").expect("setup should set cookie").to_string();
    assert!(set_cookie.contains("mion_auth="));
    assert!(set_cookie.to_ascii_lowercase().contains("httponly"));

    // Cookie authentication works without any API key header.
    let cookie = format!("mion_auth={key}");
    app.get("/api/v1/auth/me").header("Cookie", &cookie).await.assert_ok();

    let status = app.get("/api/v1/auth/mfa").header("X-API-Key", &key).await;
    status.assert_ok();
    assert_eq!(status.json()["enabled"].as_bool(), Some(false));

    let setup_mfa = app.post("/api/v1/auth/mfa/setup").header("X-API-Key", &key).await;
    setup_mfa.assert_ok();
    let secret = setup_mfa.json()["secret"].as_str().expect("secret").to_string();
    assert!(setup_mfa.json()["otpauth_url"].as_str().is_some());

    let code = totp::code_at(&secret, now_secs()).expect("code");
    let enabled = app
        .post("/api/v1/auth/mfa/enable")
        .header("X-API-Key", &key)
        .json(json!({ "code": code }))
        .await;
    enabled.assert_ok();
    let recovery_codes = enabled.json()["recovery_codes"]
        .as_array()
        .expect("recovery codes")
        .iter()
        .map(|value| value.as_str().expect("recovery code").to_string())
        .collect::<Vec<_>>();
    assert_eq!(recovery_codes.len(), 8);

    let missing = app
        .post("/api/v1/auth/login")
        .json(json!({ "email": "admin@example.com", "password": "StrongPassword123!" }))
        .await;
    missing.assert_status(401);
    assert_eq!(missing.json()["error_code"].as_str(), Some("MFA_REQUIRED"));

    let invalid = app
        .post("/api/v1/auth/login")
        .json(json!({
            "email": "admin@example.com",
            "password": "StrongPassword123!",
            "totp_code": "000000"
        }))
        .await;
    invalid.assert_status(401);
    assert_eq!(invalid.json()["error_code"].as_str(), Some("INVALID_MFA_CODE"));

    // Use the next time step so the code differs from the one consumed during enrollment.
    let login_code = totp::code_at(&secret, now_secs() + 30).expect("code");
    let login = app
        .post("/api/v1/auth/login")
        .json(json!({
            "email": "admin@example.com",
            "password": "StrongPassword123!",
            "totp_code": login_code,
            "device_name": "Web"
        }))
        .await;
    login.assert_ok();
    assert!(login.json()["plaintext_key"].as_str().is_some());
    let login_cookie = login.header("set-cookie").expect("login cookie").to_string();
    assert!(login_cookie.contains("mion_auth="));

    // Reusing the same TOTP code within its window is rejected.
    let replayed_totp = app
        .post("/api/v1/auth/login")
        .json(json!({
            "email": "admin@example.com",
            "password": "StrongPassword123!",
            "totp_code": login_code
        }))
        .await;
    replayed_totp.assert_status(401);

    let recovery_login = app
        .post("/api/v1/auth/login")
        .json(json!({
            "email": "admin@example.com",
            "password": "StrongPassword123!",
            "totp_code": recovery_codes[0]
        }))
        .await;
    recovery_login.assert_ok();
    let reused = app
        .post("/api/v1/auth/login")
        .json(json!({
            "email": "admin@example.com",
            "password": "StrongPassword123!",
            "totp_code": recovery_codes[0]
        }))
        .await;
    reused.assert_status(401);

    let disabled = app
        .post("/api/v1/auth/mfa/disable")
        .header("X-API-Key", &key)
        .json(json!({ "password": "StrongPassword123!" }))
        .await;
    disabled.assert_ok();
    assert_eq!(disabled.json()["enabled"].as_bool(), Some(false));

    app.post("/api/v1/auth/login")
        .json(json!({ "email": "admin@example.com", "password": "StrongPassword123!" }))
        .await
        .assert_ok();
}

#[laravel::test]
async fn profile_avatar_should_update_and_clear_with_validation(app: Application) {
    let (_key_id, key) = run_initial_setup(&app).await;
    let avatar = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAFgwJ/lE1JvAAAAABJRU5ErkJggg==";

    let updated = app
        .patch("/api/v1/auth/profile")
        .header("X-API-Key", &key)
        .json(json!({ "avatar": avatar }))
        .await;
    updated.assert_ok();
    let avatar_url = updated.json()["avatar"].as_str().expect("avatar url").to_string();
    assert!(
        avatar_url.starts_with("/api/v1/users/"),
        "unexpected avatar url: {avatar_url}"
    );
    assert!(avatar_url.contains("/avatar?v="), "unexpected avatar url: {avatar_url}");

    let me = app.get("/api/v1/auth/me").header("X-API-Key", &key).await;
    me.assert_ok();
    assert_eq!(me.json()["avatar"].as_str(), Some(avatar_url.as_str()));

    let served = app.get(&avatar_url).header("X-API-Key", &key).await;
    served.assert_ok();
    served.assert_header_contains("content-type", "image/png");
    let png_magic = [0x89, b'P', b'N', b'G'];
    assert!(served.bytes().starts_with(&png_magic));

    for invalid in [
        "data:image/svg+xml;base64,PHN2Zz4=",
        "https://example.com/avatar.png",
        "data:image/png;base64,",
    ] {
        let rejected = app
            .patch("/api/v1/auth/profile")
            .header("X-API-Key", &key)
            .json(json!({ "avatar": invalid }))
            .await;
        rejected.assert_status(400);
    }

    let cleared = app
        .patch("/api/v1/auth/profile")
        .header("X-API-Key", &key)
        .json(json!({ "avatar": "" }))
        .await;
    cleared.assert_ok();
    assert!(cleared.json()["avatar"].is_null());
    app.get(&avatar_url).header("X-API-Key", &key).await.assert_status(404);
}

#[laravel::test]
async fn api_key_rotation_should_issue_a_replacement_and_revoke_the_old_key(app: Application) {
    let (key_id, key) = run_initial_setup(&app).await;

    let rotated = app
        .post(format!("/api/v1/api-keys/{key_id}/rotate"))
        .header("X-API-Key", &key)
        .await;
    rotated.assert_ok();
    let replacement = rotated.json()["plaintext_key"]
        .as_str()
        .expect("replacement plaintext_key")
        .to_string();
    assert_ne!(replacement, key);

    app.get("/api/v1/auth/me")
        .header("X-API-Key", &key)
        .await
        .assert_status(401);
    app.get("/api/v1/auth/me")
        .header("X-API-Key", &replacement)
        .await
        .assert_ok();

    let rotate_revoked = app
        .post(format!("/api/v1/api-keys/{key_id}/rotate"))
        .header("X-API-Key", &replacement)
        .await;
    rotate_revoked.assert_status(400);
    assert_eq!(rotate_revoked.json()["error_code"], json!("CANNOT_ROTATE_REVOKED_KEY"));
}

#[laravel::test]
async fn api_keys_should_support_expiry_and_hide_old_revoked_keys(app: Application) {
    let (_admin_key_id, admin_key) = run_initial_setup(&app).await;

    let created = app
        .post("/api/v1/api-keys")
        .header("X-API-Key", &admin_key)
        .json(json!({ "name": "Temporary", "expires_in_days": 30 }))
        .await;
    created.assert_status(201);
    let body = created.json();
    assert!(body["api_key"]["created_at"].is_string());
    assert!(body["api_key"]["expires_at"].is_string());
    let temp_key = body["plaintext_key"].as_str().expect("plaintext_key").to_string();
    let temp_id = body["api_key"]["id"].as_u64().expect("api_key.id");

    let unlimited = app
        .post("/api/v1/api-keys")
        .header("X-API-Key", &admin_key)
        .json(json!({ "name": "Unlimited" }))
        .await;
    unlimited.assert_status(201);
    assert!(unlimited.json()["api_key"]["expires_at"].is_null());

    let invalid = app
        .post("/api/v1/api-keys")
        .header("X-API-Key", &admin_key)
        .json(json!({ "name": "Too long", "expires_in_days": 4000 }))
        .await;
    invalid.assert_status(400);

    let Some(mut row) = ApiKey::find(temp_id).await.expect("query api key") else {
        panic!("api key should exist");
    };
    let now: laravel::time::Timestamp = laravel::now().into();
    let expired_at = laravel::time::Timestamp::from_second(now.as_second() - 60).expect("past timestamp");
    update!(row {
        expires_at: Some(expired_at)
    })
    .await
    .expect("expire key");

    app.get("/api/v1/auth/me")
        .header("X-API-Key", &temp_key)
        .await
        .assert_status(401);
    let rotate_expired = app
        .post(format!("/api/v1/api-keys/{temp_id}/rotate"))
        .header("X-API-Key", &admin_key)
        .await;
    rotate_expired.assert_status(400);
    assert_eq!(rotate_expired.json()["error_code"], json!("API_KEY_EXPIRED"));

    let revoked = app
        .post("/api/v1/api-keys")
        .header("X-API-Key", &admin_key)
        .json(json!({ "name": "Recent revoked" }))
        .await;
    revoked.assert_status(201);
    let revoked_id = revoked.json()["api_key"]["id"].as_u64().expect("revoked key id");
    app.delete(format!("/api/v1/api-keys/{revoked_id}"))
        .header("X-API-Key", &admin_key)
        .await
        .assert_status(204);

    let listed = app.get("/api/v1/api-keys").header("X-API-Key", &admin_key).await;
    listed.assert_ok();
    assert!(
        listed
            .json()
            .as_array()
            .expect("keys")
            .iter()
            .any(|key| key["id"].as_u64() == Some(revoked_id))
    );

    let Some(mut row) = ApiKey::find(revoked_id).await.expect("query revoked key") else {
        panic!("revoked key should exist");
    };
    let old_revoked_at =
        laravel::time::Timestamp::from_second(now.as_second() - 2 * 24 * 60 * 60).expect("old timestamp");
    update!(row {
        revoked_at: Some(old_revoked_at)
    })
    .await
    .expect("age revoked key");

    let listed_after = app.get("/api/v1/api-keys").header("X-API-Key", &admin_key).await;
    listed_after.assert_ok();
    assert!(
        !listed_after
            .json()
            .as_array()
            .expect("keys")
            .iter()
            .any(|key| key["id"].as_u64() == Some(revoked_id))
    );
}
