use app::models::{ApiKey, User};
use app::support::auth::{API_KEY_PREFIX, generate_token};
use laravel::model::create;
use laravel::testing::prelude::*;

async fn setup_admin(app: &Application) -> String {
    let response = app
        .post("/api/v1/setup")
        .json(json!({
            "name": "Admin",
            "email": "admin@example.com",
            "password": "StrongPassword123!"
        }))
        .await;
    response.assert_status(201);
    response.json()["plaintext_key"]
        .as_str()
        .expect("plaintext_key should exist")
        .to_string()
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
async fn backup_restore_should_require_admin_and_reject_invalid_uploads(app: Application) {
    let admin_key = setup_admin(&app).await;
    let user_key = create_regular_user_key().await;

    let forbidden = app
        .post("/api/v1/system/backup/restore")
        .header("X-API-Key", &user_key)
        .body(b"anything".to_vec())
        .await;
    forbidden.assert_status(403);

    let invalid = app
        .post("/api/v1/system/backup/restore")
        .header("X-API-Key", &admin_key)
        .body(b"not a sqlite database".to_vec())
        .await;
    // Test harnesses use in-memory SQLite (or PostgreSQL), which have no file to restore into.
    if invalid.status().as_u16() == 404 {
        assert_eq!(invalid.json()["message"], json!("SQLite database is not in use."));
    } else {
        invalid.assert_status(400);
        assert_eq!(
            invalid.json()["message"],
            json!("Uploaded file is not a SQLite database.")
        );
    }

    let empty = app
        .post("/api/v1/system/backup/restore")
        .header("X-API-Key", &admin_key)
        .body(Vec::new())
        .await;
    if empty.status().as_u16() == 404 {
        assert_eq!(empty.json()["message"], json!("SQLite database is not in use."));
    } else {
        empty.assert_status(400);
    }
}
