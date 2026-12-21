use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use app::models::{ApiKey, User};
use app::support::auth::{API_KEY_PREFIX, generate_token};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const FEED_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
  <channel>
    <title>Shared Show</title>
    <item>
      <guid>ep-001</guid>
      <title>Shared Episode</title>
      <enclosure url="https://cdn.example.com/shared.mp3" length="5000" type="audio/mpeg" />
      <itunes:duration>00:02:00</itunes:duration>
    </item>
  </channel>
</rss>"#;

fn app_with_private_urls() -> Application {
    static NEXT_TEST: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_TEST.fetch_add(1, Ordering::SeqCst);
    let data_dir = std::env::temp_dir().join(format!("mion-shared-test-{}-{id}", std::process::id()));
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("DATA_DIR", data_dir.to_string_lossy().to_string())
        .with_env("MEDIA_DIR", data_dir.join("media").to_string_lossy().to_string())
        .create()
}

async fn spawn_feed_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let feed = Arc::new(FEED_XML.to_string());
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let feed = Arc::clone(&feed);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let (status, content_type, body) = if req.starts_with("GET /feed.xml") {
                    ("200 OK", "application/rss+xml", feed.as_str().to_string())
                } else {
                    ("404 Not Found", "text/plain", "no".to_string())
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    });
    format!("http://{addr}/feed.xml")
}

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
        .expect("plaintext_key")
        .to_string()
}

async fn create_user_with_key(role: &str) -> String {
    let mut user = User::factory().create().await.expect("user");
    update!(user { role }).await.expect("update role");
    let token = generate_token(API_KEY_PREFIX);
    create!(ApiKey {
        user_id: user.id,
        name: "Test key",
        key_prefix: &token.prefix,
        key_hash: &token.hash,
    })
    .await
    .expect("api key");
    token.plaintext
}

async fn user_id_by_email(app: &Application, admin_key: &str, email: &str) -> u64 {
    let users = app.get("/api/v1/users").header("X-API-Key", admin_key).await;
    users.assert_ok();
    users
        .json()
        .as_array()
        .expect("users")
        .iter()
        .find(|user| user["email"].as_str() == Some(email))
        .and_then(|user| user["id"].as_u64())
        .expect("user id")
}

#[laravel::test(app = app_with_private_urls)]
async fn shared_library_and_role_permissions_should_work(app: Application) {
    let feed_url = spawn_feed_server().await;
    let admin_key = setup_admin(&app).await;

    let created = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &admin_key)
        .json(json!({ "rss_url": feed_url }))
        .await;
    created.assert_status(201);
    let podcast_id = created.json()["id"].as_u64().expect("podcast id");

    let guest_key = create_user_with_key("guest").await;
    let user_key = create_user_with_key("user").await;
    let manager_key = create_user_with_key("manager").await;

    // Guests cannot subscribe or manage sharing.
    app.post("/api/v1/podcasts")
        .header("X-API-Key", &guest_key)
        .json(json!({ "rss_url": "https://example.com/other.xml" }))
        .await
        .assert_status(403);
    app.patch(format!("/api/v1/podcasts/{podcast_id}/sharing"))
        .header("X-API-Key", &guest_key)
        .json(json!({ "shared": true }))
        .await
        .assert_status(403);

    // Share the show; guests now see it and its episodes.
    let shared = app
        .patch(format!("/api/v1/podcasts/{podcast_id}/sharing"))
        .header("X-API-Key", &manager_key)
        .json(json!({ "shared": true }))
        .await;
    shared.assert_ok();
    assert_eq!(shared.json()["is_shared"].as_bool(), Some(true));

    let guest_podcasts = app.get("/api/v1/podcasts").header("X-API-Key", &guest_key).await;
    guest_podcasts.assert_ok();
    let list = guest_podcasts.json();
    let list = list.as_array().expect("podcasts array");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["id"].as_u64(), Some(podcast_id));
    assert_eq!(list[0]["is_shared"].as_bool(), Some(true));
    assert_eq!(list[0]["subscribed"].as_bool(), Some(false));

    let episodes = app
        .get(format!("/api/v1/episodes?podcast_id={podcast_id}"))
        .header("X-API-Key", &guest_key)
        .await;
    episodes.assert_ok();
    let episode_id = episodes.json()[0]["id"].as_u64().expect("episode id");
    app.get(format!("/api/v1/episodes/{episode_id}"))
        .header("X-API-Key", &guest_key)
        .await
        .assert_ok();

    // Guests cannot download shared episodes.
    app.post(format!("/api/v1/episodes/{episode_id}/download"))
        .header("X-API-Key", &guest_key)
        .await
        .assert_status(403);

    // Regular users cannot toggle sharing.
    app.patch(format!("/api/v1/podcasts/{podcast_id}/sharing"))
        .header("X-API-Key", &user_key)
        .json(json!({ "shared": false }))
        .await
        .assert_status(403);

    // Bulk episode actions operate on accessible episodes.
    let bulk_played = app
        .post("/api/v1/library/bulk")
        .header("X-API-Key", &guest_key)
        .json(json!({ "action": "mark_played", "episode_ids": [episode_id, 99999] }))
        .await;
    bulk_played.assert_ok();
    assert_eq!(bulk_played.json()["processed"].as_u64(), Some(1));
    assert_eq!(
        bulk_played.json()["skipped_episode_ids"].as_array().map(Vec::len),
        Some(1)
    );
    let detail = app
        .get(format!("/api/v1/episodes/{episode_id}"))
        .header("X-API-Key", &guest_key)
        .await;
    assert_eq!(detail.json()["completed"].as_bool(), Some(true));
    assert_eq!(detail.json()["position_seconds"].as_i64(), Some(120));

    app.post("/api/v1/library/bulk")
        .header("X-API-Key", &guest_key)
        .json(json!({ "action": "mark_unplayed", "episode_ids": [episode_id] }))
        .await
        .assert_ok();
    let detail = app
        .get(format!("/api/v1/episodes/{episode_id}"))
        .header("X-API-Key", &guest_key)
        .await;
    assert_eq!(detail.json()["completed"].as_bool(), Some(false));
    assert_eq!(detail.json()["position_seconds"].as_i64(), Some(0));

    app.post("/api/v1/library/bulk")
        .header("X-API-Key", &guest_key)
        .json(json!({ "action": "queue_append", "episode_ids": [episode_id] }))
        .await
        .assert_ok();
    let queue = app.get("/api/v1/queue").header("X-API-Key", &guest_key).await;
    queue.assert_ok();
    assert_eq!(queue.json()["items"].as_array().map(Vec::len), Some(1));

    // Turning sharing off hides the show again from non-subscribers.
    app.patch(format!("/api/v1/podcasts/{podcast_id}/sharing"))
        .header("X-API-Key", &manager_key)
        .json(json!({ "shared": false }))
        .await
        .assert_ok();
    let guest_podcasts = app.get("/api/v1/podcasts").header("X-API-Key", &guest_key).await;
    assert_eq!(guest_podcasts.json().as_array().map(Vec::len), Some(0));
    app.get(format!("/api/v1/episodes/{episode_id}"))
        .header("X-API-Key", &guest_key)
        .await
        .assert_status(404);

    // Admin can change roles, but cannot remove the last admin.
    let guest_id = user_id_by_email(&app, &admin_key, "admin@example.com").await;
    app.patch(format!("/api/v1/users/{guest_id}"))
        .header("X-API-Key", &admin_key)
        .json(json!({ "role": "user" }))
        .await
        .assert_status(400);
}

#[laravel::test(app = app_with_private_urls)]
async fn manager_role_can_manage_library_and_invites_validate_roles(app: Application) {
    let admin_key = setup_admin(&app).await;
    let manager_key = create_user_with_key("manager").await;

    let invite = app
        .post("/api/v1/invites")
        .header("X-API-Key", &admin_key)
        .json(json!({ "role": "guest", "expires_in_hours": 24 }))
        .await;
    invite.assert_status(201);

    app.post("/api/v1/invites")
        .header("X-API-Key", &admin_key)
        .json(json!({ "role": "superuser", "expires_in_hours": 24 }))
        .await
        .assert_status(400);

    // Managers cannot list users or edit server settings.
    app.get("/api/v1/users")
        .header("X-API-Key", &manager_key)
        .await
        .assert_status(403);
    app.patch("/api/v1/settings/server")
        .header("X-API-Key", &manager_key)
        .json(json!({ "refresh_interval_minutes": 30 }))
        .await
        .assert_status(403);
}
