use app::models::{ApiKey, User};
use app::support::auth::{API_KEY_PREFIX, generate_token};
use laravel::model::create;
use laravel::testing::prelude::*;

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
