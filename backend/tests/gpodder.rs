use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const RSS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Mion Sync Show</title>
    <item>
      <guid>ep-sync-001</guid>
      <title>Sync Episode</title>
      <enclosure url="https://cdn.example.com/sync.mp3" length="50000" type="audio/mpeg" />
    </item>
  </channel>
</rss>"#;

async fn spawn_rss_server(xml: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback listener should bind");
    let addr = listener.local_addr().expect("listener should have local addr");
    let hits = Arc::new(AtomicUsize::new(0));

    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let hits = Arc::clone(&hits);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                hits.fetch_add(1, Ordering::SeqCst);

                let response = if req.to_ascii_lowercase().contains("if-none-match: \"v1\"") {
                    "HTTP/1.1 304 Not Modified\r\nContent-Length: 0\r\n\r\n".to_string()
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/rss+xml\r\nETag: \"v1\"\r\nContent-Length: {}\r\n\r\n{xml}",
                        xml.len()
                    )
                };
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    });

    format!("http://{addr}/feed.xml")
}

fn app_with_private_urls() -> Application {
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .create()
}

fn base64_encode(input: &str) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = input.as_bytes();
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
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
        .expect("plaintext_key should exist")
        .to_string()
}

fn basic_auth(key: &str) -> String {
    format!("Basic {}", base64_encode(&format!("admin@example.com:{key}")))
}

#[laravel::test(app = app_with_private_urls)]
async fn gpodder_sync_should_manage_devices_subscriptions_and_episode_actions(app: Application) {
    let feed_url = spawn_rss_server(RSS_XML).await;
    let key = setup_admin(&app).await;

    // Unauthenticated requests are rejected with a Basic challenge.
    let unauth = app.get("/api/2/devices/admin@example.com.json").await;
    unauth.assert_status(401);
    assert!(
        unauth
            .header("www-authenticate")
            .or_else(|| unauth.header("WWW-Authenticate"))
            .is_some()
    );

    let auth = basic_auth(&key);

    app.post("/api/2/auth/admin@example.com/login.json")
        .header("Authorization", &auth)
        .await
        .assert_ok()
        .assert_json(json!({ "status": "ok" }));

    // Subscribe to a feed through the regular API so an episode exists.
    let created = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": feed_url }))
        .await;
    created.assert_status(201);

    app.get("/api/2/devices/admin@example.com.json")
        .header("Authorization", &auth)
        .await
        .assert_ok()
        .assert_json(json!([]));

    let device = app
        .post("/api/2/devices/admin@example.com/pixel.json")
        .header("Authorization", &auth)
        .json(json!({ "caption": "Pixel", "type": "mobile" }))
        .await;
    device.assert_ok();
    assert_eq!(device.json()["id"].as_str(), Some("pixel"));
    assert_eq!(device.json()["caption"].as_str(), Some("Pixel"));
    assert_eq!(device.json()["subscriptions"].as_u64(), Some(1));

    let patched = app
        .patch("/api/2/devices/admin@example.com/pixel.json")
        .header("Authorization", &auth)
        .json(json!({ "caption": "Pixel 9" }))
        .await;
    patched.assert_ok();
    assert_eq!(patched.json()["caption"].as_str(), Some("Pixel 9"));
    assert_eq!(patched.json()["type"].as_str(), Some("mobile"));

    app.post("/api/2/devices/admin@example.com/pixel.json")
        .header("Authorization", &auth)
        .json(json!({ "caption": "Pixel 9" }))
        .await
        .assert_ok();

    // Full subscription list.
    let full = app
        .get("/api/2/subscriptions/admin@example.com/pixel.json")
        .header("Authorization", &auth)
        .await;
    full.assert_ok();
    assert_eq!(full.json()["add"].as_array().map(Vec::len), Some(1));
    assert_eq!(full.json()["add"][0].as_str(), Some(feed_url.as_str()));
    assert_eq!(full.json()["remove"].as_array().map(Vec::len), Some(0));
    let first_timestamp = full.json()["timestamp"].as_i64().expect("timestamp");

    // Unsubscribe via delta and verify it shows up in the `since` delta.
    app.post("/api/2/subscriptions/admin@example.com/pixel.json")
        .header("Authorization", &auth)
        .json(json!({ "add": [], "remove": [feed_url] }))
        .await
        .assert_ok();

    let delta = app
        .get(format!(
            "/api/2/subscriptions/admin@example.com/pixel.json?since={}",
            first_timestamp - 1
        ))
        .header("Authorization", &auth)
        .await;
    delta.assert_ok();
    assert_eq!(delta.json()["add"].as_array().map(Vec::len), Some(0));
    assert_eq!(delta.json()["remove"][0].as_str(), Some(feed_url.as_str()));

    // Episode actions round-trip.
    app.post("/api/2/episodes/admin@example.com.json")
        .header("Authorization", &auth)
        .json(json!([{
            "podcast": feed_url,
            "episode": "https://cdn.example.com/sync.mp3",
            "action": "play",
            "position": 120,
            "total": 600,
            "timestamp": "2026-01-02T03:04:05Z"
        }]))
        .await
        .assert_ok();

    let actions = app
        .get("/api/2/episodes/admin@example.com.json?since=0")
        .header("Authorization", &auth)
        .await;
    actions.assert_ok();
    let list = actions.json()["actions"].as_array().expect("actions array").clone();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["podcast"].as_str(), Some(feed_url.as_str()));
    assert_eq!(list[0]["episode"].as_str(), Some("https://cdn.example.com/sync.mp3"));
    assert_eq!(list[0]["action"].as_str(), Some("play"));
    assert_eq!(list[0]["position"].as_i64(), Some(120));
    assert_eq!(list[0]["total"].as_i64(), Some(600));

    // Filter by podcast / episode URL.
    let filtered = app
        .get("/api/2/episodes/admin@example.com.json?podcast=https%3A%2F%2Fother.example.com%2Ffeed.xml")
        .header("Authorization", &auth)
        .await;
    filtered.assert_ok();
    assert_eq!(filtered.json()["actions"].as_array().map(Vec::len), Some(0));

    // Future `since` returns nothing.
    let future = app
        .get("/api/2/episodes/admin@example.com.json?since=4102444800")
        .header("Authorization", &auth)
        .await;
    future.assert_ok();
    assert_eq!(future.json()["actions"].as_array().map(Vec::len), Some(0));

    // "new" resets progress; "download" / "delete" are accepted no-ops.
    app.post("/api/2/episodes/admin@example.com.json")
        .header("Authorization", &auth)
        .json(json!([
            {
                "podcast": feed_url,
                "episode": "https://cdn.example.com/sync.mp3",
                "action": "download",
                "timestamp": "2026-01-03T00:00:00Z"
            }
        ]))
        .await
        .assert_ok();
    app.post("/api/2/episodes/admin@example.com.json")
        .header("Authorization", &auth)
        .json(json!([
            {
                "podcast": feed_url,
                "episode": "https://cdn.example.com/sync.mp3",
                "action": "play",
                "position": 300,
                "total": 600,
                "timestamp": "2026-01-03T00:01:00Z"
            }
        ]))
        .await
        .assert_ok();
    app.post("/api/2/episodes/admin@example.com.json")
        .header("Authorization", &auth)
        .json(json!([
            {
                "podcast": feed_url,
                "episode": "https://cdn.example.com/sync.mp3",
                "action": "new",
                "timestamp": "2026-01-03T00:02:00Z"
            }
        ]))
        .await
        .assert_ok();

    let reset = app
        .get("/api/2/episodes/admin@example.com.json?since=0")
        .header("Authorization", &auth)
        .await;
    reset.assert_ok();
    assert_eq!(reset.json()["actions"][0]["position"].as_i64(), Some(0));
}
