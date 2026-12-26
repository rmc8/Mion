use std::sync::atomic::{AtomicUsize, Ordering};

use app::models::{ApiKey, User};
use app::support::auth::{API_KEY_PREFIX, generate_token};
use laravel::model::create;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const FEED_A: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:podcast="https://podcastindex.org/namespace/1.0">
  <channel>
    <title>Alice Show</title>
    <podcast:person role="host" group="cast" href="https://example.com/alice">Alice</podcast:person>
    <item>
      <guid>host-ep</guid>
      <title>Host Episode</title>
      <enclosure url="https://cdn.example.com/host.mp3" length="1000" type="audio/mpeg" />
    </item>
  </channel>
</rss>"#;

const FEED_B: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:podcast="https://podcastindex.org/namespace/1.0">
  <channel>
    <title>Guest Show</title>
    <item>
      <guid>guest-ep</guid>
      <title>Guest Episode</title>
      <enclosure url="https://cdn.example.com/guest.mp3" length="1000" type="audio/mpeg" />
      <podcast:person role="guest" href="https://Example.com/ALICE/">Alice</podcast:person>
    </item>
  </channel>
</rss>"#;

fn app_with_private_urls() -> Application {
    static NEXT_TEST: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_TEST.fetch_add(1, Ordering::SeqCst);
    let data_dir = std::env::temp_dir().join(format!("mion-follows-test-{}-{id}", std::process::id()));
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("DATA_DIR", data_dir.to_string_lossy().to_string())
        .with_env("MEDIA_DIR", data_dir.join("media").to_string_lossy().to_string())
        .create()
}

async fn spawn_feed_server() -> (String, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let (status, content_type, body) = if req.starts_with("GET /a.xml") {
                    ("200 OK", "application/rss+xml", FEED_A)
                } else if req.starts_with("GET /b.xml") {
                    ("200 OK", "application/rss+xml", FEED_B)
                } else {
                    ("404 Not Found", "text/plain", "no")
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    });
    (format!("http://{addr}/a.xml"), format!("http://{addr}/b.xml"))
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

async fn create_user_with_key() -> String {
    let user = User::factory().create().await.expect("user");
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

#[laravel::test(app = app_with_private_urls)]
async fn host_follows_should_aggregate_episodes_across_shows_and_scope_users(app: Application) {
    let (feed_a, feed_b) = spawn_feed_server().await;
    let admin_key = setup_admin(&app).await;

    for feed in [&feed_a, &feed_b] {
        app.post("/api/v1/podcasts")
            .header("X-API-Key", &admin_key)
            .json(json!({ "rss_url": feed }))
            .await
            .assert_status(201);
    }

    // Suggestions list unfollowed persons discovered in the accessible library.
    let suggestions = app
        .get("/api/v1/person-follows/suggestions")
        .header("X-API-Key", &admin_key)
        .await;
    suggestions.assert_ok();
    let suggested = suggestions.json();
    let suggested_items = suggested.as_array().expect("suggestions");
    assert_eq!(suggested_items.len(), 1);
    assert_eq!(
        suggested_items[0]["key"].as_str(),
        Some("href:https://example.com/alice")
    );
    assert_eq!(suggested_items[0]["name"].as_str(), Some("Alice"));
    assert_eq!(suggested_items[0]["role"].as_str(), Some("host"));
    assert_eq!(suggested_items[0]["group"].as_str(), Some("cast"));

    let created = app
        .post("/api/v1/person-follows")
        .header("X-API-Key", &admin_key)
        .json(json!({
            "name": "Alice",
            "role": "host",
            "group_name": "cast",
            "href": "https://example.com/alice",
            "img": "https://example.com/alice.jpg"
        }))
        .await;
    created.assert_status(201);
    let follow_id = created.json()["id"].as_u64().expect("follow id");
    assert_eq!(created.json()["key"].as_str(), Some("href:https://example.com/alice"));

    // Re-following with a normalized equivalent href updates the same follow.
    let duplicate = app
        .post("/api/v1/person-follows")
        .header("X-API-Key", &admin_key)
        .json(json!({
            "name": "Alice",
            "href": "https://Example.com/ALICE/"
        }))
        .await;
    duplicate.assert_ok();
    assert_eq!(duplicate.json()["id"].as_u64(), Some(follow_id));

    let after_follow = app
        .get("/api/v1/person-follows/suggestions")
        .header("X-API-Key", &admin_key)
        .await;
    after_follow.assert_ok();
    assert_eq!(after_follow.json().as_array().expect("suggestions").len(), 0);

    // Smart playlists and the inbox can filter to followed hosts.
    let smart = app
        .post("/api/v1/smart-playlists")
        .header("X-API-Key", &admin_key)
        .json(json!({
            "name": "Followed hosts",
            "filters": { "followed_hosts": true }
        }))
        .await;
    smart.assert_status(201);
    let smart_id = smart.json()["id"].as_u64().expect("smart id");
    let smart_episodes = app
        .get(format!("/api/v1/smart-playlists/{smart_id}/episodes"))
        .header("X-API-Key", &admin_key)
        .await;
    smart_episodes.assert_ok();
    assert_eq!(smart_episodes.json()["items"].as_array().expect("smart items").len(), 2);
    let followed_inbox = app
        .get("/api/v1/inbox?view=followed")
        .header("X-API-Key", &admin_key)
        .await;
    followed_inbox.assert_ok();
    assert_eq!(followed_inbox.json()["items"].as_array().expect("inbox items").len(), 2);

    let detail = app
        .get(format!("/api/v1/person-follows/{follow_id}/episodes"))
        .header("X-API-Key", &admin_key)
        .await;
    detail.assert_ok();
    let podcasts = detail.json()["podcasts"].as_array().expect("podcasts").clone();
    assert_eq!(podcasts.len(), 2);
    let episodes = detail.json()["episodes"].as_array().expect("episodes").clone();
    let titles: Vec<&str> = episodes
        .iter()
        .filter_map(|episode| episode["title"].as_str())
        .collect();
    assert!(titles.contains(&"Host Episode"));
    assert!(titles.contains(&"Guest Episode"));
    // Channel-level match includes all show episodes; item-level match adds the guest episode.
    assert_eq!(episodes.len(), 2);

    let feed = app
        .get("/api/v1/person-follows/episodes")
        .header("X-API-Key", &admin_key)
        .await;
    feed.assert_ok();
    let feed_json = feed.json();
    let feed_titles: Vec<&str> = feed_json["items"]
        .as_array()
        .expect("feed items")
        .iter()
        .filter_map(|episode| episode["title"].as_str())
        .collect();
    assert!(feed_titles.contains(&"Host Episode"));
    assert!(feed_titles.contains(&"Guest Episode"));

    // Invalid image URLs are rejected.
    app.post("/api/v1/person-follows")
        .header("X-API-Key", &admin_key)
        .json(json!({
            "name": "Alice",
            "href": "https://example.com/alice",
            "img": "javascript:alert(1)"
        }))
        .await
        .assert_status(400);

    // Follows are scoped to their owner.
    let other_key = create_user_with_key().await;
    let other_list = app.get("/api/v1/person-follows").header("X-API-Key", &other_key).await;
    other_list.assert_ok();
    assert_eq!(other_list.json().as_array().expect("follows").len(), 0);
    let other_suggestions = app
        .get("/api/v1/person-follows/suggestions")
        .header("X-API-Key", &other_key)
        .await;
    other_suggestions.assert_ok();
    assert_eq!(other_suggestions.json().as_array().expect("suggestions").len(), 0);
    let other_feed = app
        .get("/api/v1/person-follows/episodes")
        .header("X-API-Key", &other_key)
        .await;
    other_feed.assert_ok();
    assert_eq!(other_feed.json()["items"].as_array().expect("feed items").len(), 0);
    app.delete(format!("/api/v1/person-follows/{follow_id}"))
        .header("X-API-Key", &other_key)
        .await
        .assert_status(404);
    app.get(format!("/api/v1/person-follows/{follow_id}/episodes"))
        .header("X-API-Key", &other_key)
        .await
        .assert_status(404);

    app.delete(format!("/api/v1/person-follows/{follow_id}"))
        .header("X-API-Key", &admin_key)
        .await
        .assert_status(204);
    let list = app.get("/api/v1/person-follows").header("X-API-Key", &admin_key).await;
    list.assert_ok();
    assert_eq!(list.json().as_array().expect("follows").len(), 0);
}
