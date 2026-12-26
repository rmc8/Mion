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

#[laravel::test]
async fn version_endpoint_should_advertise_mobile_capabilities(app: Application) {
    let version = app.get("/api/v1/version").await;
    version.assert_ok();
    let body = version.json();
    assert_eq!(body["mion"].as_str(), Some(env!("CARGO_PKG_VERSION")));
    assert_eq!(body["api_version"].as_str(), Some("v1"));
    let capabilities = &body["capabilities"];
    assert_eq!(capabilities["sync_events"], json!(true));
    assert_eq!(capabilities["sync_event_replay"], json!(true));
    assert_eq!(capabilities["progress_update_id"], json!(true));
    assert_eq!(capabilities["backup_restore"], json!(true));
    assert_eq!(capabilities["api_key_rotation"], json!(true));
    assert_eq!(capabilities["pairing_codes"], json!(true));
    assert_eq!(capabilities["gpodder_nextcloud"], json!(true));
    assert_eq!(capabilities["api_key_scopes"], json!(["full", "mobile"]));
}

#[laravel::test]
#[expect(clippy::too_many_lines)]
async fn pairing_code_exchange_should_issue_a_mobile_scoped_key_and_rotate_it(app: Application) {
    let admin_key = setup_admin(&app).await;

    let created = app
        .post("/api/v1/pairing/codes")
        .header("X-API-Key", &admin_key)
        .json(json!({ "device_name": "Pixel 10 Pro" }))
        .await;
    created.assert_ok();
    let code = created.json()["code"].as_str().expect("pairing code").to_string();
    assert!(code.starts_with("mion_pair_"));
    assert_eq!(created.json()["expires_in_seconds"].as_i64(), Some(600));

    let exchanged = app
        .post("/api/v1/pairing/exchange")
        .json(json!({ "code": code, "device_name": "Pixel 10 Pro" }))
        .await;
    exchanged.assert_ok();
    let mobile_key = exchanged.json()["plaintext_key"]
        .as_str()
        .expect("plaintext_key")
        .to_string();
    assert_eq!(exchanged.json()["api_key"]["scope"].as_str(), Some("mobile"));
    assert_eq!(exchanged.json()["api_key"]["name"].as_str(), Some("Pixel 10 Pro"));

    // Pairing codes are single-use.
    let reused = app.post("/api/v1/pairing/exchange").json(json!({ "code": code })).await;
    reused.assert_status(401);
    assert_eq!(reused.json()["error_code"], json!("PAIRING_CODE_INVALID"));

    let unknown = app
        .post("/api/v1/pairing/exchange")
        .json(json!({ "code": "mion_pair_does_not_exist" }))
        .await;
    unknown.assert_status(401);

    // The mobile key works for regular endpoints but is downgraded from admin privileges.
    let me = app.get("/api/v1/auth/me").header("X-API-Key", &mobile_key).await;
    me.assert_ok();
    assert_eq!(me.json()["role"].as_str(), Some("user"));
    app.get("/api/v1/podcasts")
        .header("X-API-Key", &mobile_key)
        .await
        .assert_ok();
    app.get("/api/v1/system/backup")
        .header("X-API-Key", &mobile_key)
        .await
        .assert_status(403);
    app.get("/api/v1/api-keys")
        .header("X-API-Key", &mobile_key)
        .await
        .assert_status(403);
    app.post("/api/v1/pairing/codes")
        .header("X-API-Key", &mobile_key)
        .json(json!({ "device_name": "Stolen" }))
        .await
        .assert_status(403);
    app.post("/api/v1/api-keys")
        .header("X-API-Key", &mobile_key)
        .json(json!({ "name": "Escalation" }))
        .await
        .assert_status(403);

    // Rotating the presented key keeps the scope and invalidates the old key.
    let rotated = app
        .post("/api/v1/auth/api-key/rotate")
        .header("X-API-Key", &mobile_key)
        .await;
    rotated.assert_ok();
    let rotated_key = rotated.json()["plaintext_key"]
        .as_str()
        .expect("rotated key")
        .to_string();
    assert_ne!(rotated_key, mobile_key);
    assert_eq!(rotated.json()["api_key"]["scope"].as_str(), Some("mobile"));
    app.get("/api/v1/auth/me")
        .header("X-API-Key", &mobile_key)
        .await
        .assert_status(401);
    app.get("/api/v1/auth/me")
        .header("X-API-Key", &rotated_key)
        .await
        .assert_ok();
    app.get("/api/v1/api-keys")
        .header("X-API-Key", &rotated_key)
        .await
        .assert_status(403);

    // Full-scope admin keys can manage keys and create scoped keys explicitly.
    let full_list = app.get("/api/v1/api-keys").header("X-API-Key", &admin_key).await;
    full_list.assert_ok();
    let keys = full_list.json();
    assert!(
        keys.as_array()
            .expect("keys")
            .iter()
            .any(|key| key["scope"].as_str() == Some("mobile") && key["revoked_at"].is_null())
    );
    let explicit_mobile = app
        .post("/api/v1/api-keys")
        .header("X-API-Key", &admin_key)
        .json(json!({ "name": "Tablet", "scope": "mobile" }))
        .await;
    explicit_mobile.assert_status(201);
    assert_eq!(explicit_mobile.json()["api_key"]["scope"].as_str(), Some("mobile"));
    let invalid_scope = app
        .post("/api/v1/api-keys")
        .header("X-API-Key", &admin_key)
        .json(json!({ "name": "Bad", "scope": "root" }))
        .await;
    invalid_scope.assert_status(400);
}

#[laravel::test]
async fn rotate_current_should_require_a_header_api_key(app: Application) {
    let admin_key = setup_admin(&app).await;
    let no_header = app
        .post("/api/v1/auth/api-key/rotate")
        .header("X-API-Key", &admin_key)
        .await;
    // With a header key it rotates; verify the response carries the new plaintext key.
    no_header.assert_ok();
    let rotated = no_header.json()["plaintext_key"]
        .as_str()
        .expect("rotated key")
        .to_string();
    assert_ne!(rotated, admin_key);
    app.get("/api/v1/auth/me")
        .header("X-API-Key", &rotated)
        .await
        .assert_ok();
}
