use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::models::{ApiKey, User};
use app::support::auth::{API_KEY_PREFIX, generate_token};
use laravel::model::create;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

// Valid P-256 subscription keys from the web-push test fixtures.
const P256DH: &str = "BH1HTeKM7-NwaLGHEqxeu2IamQaVVLkcsFHPIHmsCnqxcBHPQBprF41bEMOr3O1hUQ2jU1opNEm1F_lZV_sxMP8";
const AUTH: &str = "sBXU5_tIYz-5w7G2B25BEw";

#[derive(Debug, Clone)]
struct CapturedPush {
    headers: HashMap<String, String>,
    body_len: usize,
}

fn app_with_private_urls() -> Application {
    static NEXT_TEST: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_TEST.fetch_add(1, Ordering::SeqCst);
    let data_dir = std::env::temp_dir().join(format!("mion-push-test-{}-{id}", std::process::id()));
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("DATA_DIR", data_dir.to_string_lossy().to_string())
        .with_env("MEDIA_DIR", data_dir.join("media").to_string_lossy().to_string())
        .create()
}

async fn spawn_feed_server(include_third: Arc<AtomicBool>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind feed");
    let addr = listener.local_addr().expect("feed addr");
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let include_third = include_third.load(Ordering::SeqCst);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let third = if include_third {
                    r#"<item><guid>ep-3</guid><title>Third Episode</title><enclosure url="http://127.0.0.1/ep3.mp3" length="10" type="audio/mpeg" /></item>"#
                } else {
                    ""
                };
                let xml = format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:podcast="https://podcastindex.org/namespace/1.0">
  <channel>
    <title>Push Show</title>
    <podcast:person role="host" href="https://example.com/alice">Alice</podcast:person>
    <item><guid>ep-1</guid><title>First Episode</title><enclosure url="http://127.0.0.1/ep1.mp3" length="10" type="audio/mpeg" /></item>
    <item><guid>ep-2</guid><title>Second Episode</title><enclosure url="http://127.0.0.1/ep2.mp3" length="10" type="audio/mpeg" /></item>
    {third}
  </channel>
</rss>"#
                );
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/rss+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    xml.len(),
                    xml
                );
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    });
    format!("http://{addr}/feed.xml")
}

async fn spawn_push_server(captured: Arc<Mutex<Vec<CapturedPush>>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind push");
    let addr = listener.local_addr().expect("push addr");
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let captured = Arc::clone(&captured);
            tokio::spawn(async move {
                let mut data = Vec::new();
                let mut buf = [0u8; 4096];
                let mut content_length: Option<usize> = None;
                let mut header_end = None;
                loop {
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    data.extend_from_slice(&buf[..n]);
                    if header_end.is_none()
                        && let Some(pos) = data.windows(4).position(|window| window == b"\r\n\r\n")
                    {
                        header_end = Some(pos + 4);
                        let headers_text = String::from_utf8_lossy(&data[..pos]);
                        for line in headers_text.lines().skip(1) {
                            if let Some((name, value)) = line.split_once(':')
                                && name.trim().eq_ignore_ascii_case("content-length")
                            {
                                content_length = value.trim().parse::<usize>().ok();
                            }
                        }
                    }
                    if let Some(end) = header_end
                        && data.len() >= end + content_length.unwrap_or(0)
                    {
                        let headers_text = String::from_utf8_lossy(&data[..end - 4]);
                        let mut headers = HashMap::new();
                        for line in headers_text.lines().skip(1) {
                            if let Some((name, value)) = line.split_once(':') {
                                headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
                            }
                        }
                        captured.lock().expect("lock captured").push(CapturedPush {
                            headers,
                            body_len: data.len().saturating_sub(end),
                        });
                        break;
                    }
                }
                let _ = socket
                    .write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
            });
        }
    });
    format!("http://{addr}/push")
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
async fn push_should_deliver_to_subscribers_and_followers(app: Application) {
    let include_third = Arc::new(AtomicBool::new(false));
    let captured = Arc::new(Mutex::new(Vec::new()));
    let feed_url = spawn_feed_server(Arc::clone(&include_third)).await;
    let push_endpoint = spawn_push_server(Arc::clone(&captured)).await;
    let admin_key = setup_admin(&app).await;

    let config = app.get("/api/v1/push/config").header("X-API-Key", &admin_key).await;
    config.assert_ok();
    let public_key = config.json()["public_key"].as_str().expect("public key").to_string();
    assert!(public_key.len() > 40);
    let config_again = app.get("/api/v1/push/config").header("X-API-Key", &admin_key).await;
    config_again.assert_ok();
    assert_eq!(config_again.json()["public_key"].as_str(), Some(public_key.as_str()));

    let podcast = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &admin_key)
        .json(json!({ "rss_url": feed_url }))
        .await;
    podcast.assert_status(201);
    let podcast_id = podcast.json()["id"].as_u64().expect("podcast id");

    // Rejecting a private endpoint when private URLs are disallowed is covered by validation;
    // register the admin's and a follower's subscription against the mock push endpoint.
    let subscribed = app
        .post("/api/v1/push/subscriptions")
        .header("X-API-Key", &admin_key)
        .json(json!({
            "endpoint": format!("{push_endpoint}/admin"),
            "keys": { "p256dh": P256DH, "auth": AUTH }
        }))
        .await;
    subscribed.assert_status(201);

    let follower_key = create_user_with_key().await;
    app.post("/api/v1/person-follows")
        .header("X-API-Key", &follower_key)
        .json(json!({ "name": "Alice", "href": "https://example.com/alice" }))
        .await
        .assert_status(201);
    app.post("/api/v1/push/subscriptions")
        .header("X-API-Key", &follower_key)
        .json(json!({
            "endpoint": format!("{push_endpoint}/follower"),
            "keys": { "p256dh": P256DH, "auth": AUTH }
        }))
        .await
        .assert_status(201);

    include_third.store(true, Ordering::SeqCst);
    let refreshed = app
        .post(format!("/api/v1/podcasts/{podcast_id}/refresh"))
        .header("X-API-Key", &admin_key)
        .await;
    refreshed.assert_ok();
    assert_eq!(refreshed.json()["added_episodes"].as_u64(), Some(1));

    let mut received = Vec::new();
    for _ in 0..40 {
        received = captured.lock().expect("lock captured").clone();
        if received.len() >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(received.len(), 2, "expected push for subscriber and follower");
    for push in &received {
        assert!(push.body_len > 0, "encrypted payload should be present");
        assert_eq!(
            push.headers.get("content-encoding").map(String::as_str),
            Some("aes128gcm")
        );
        assert!(push.headers.contains_key("ttl"));
        assert!(
            push.headers
                .get("authorization")
                .is_some_and(|value| value.starts_with("vapid t=")),
            "missing VAPID authorization header"
        );
    }

    let tested = app.post("/api/v1/push/test").header("X-API-Key", &admin_key).await;
    tested.assert_ok();
    assert_eq!(tested.json()["sent"].as_u64(), Some(1));
    assert_eq!(tested.json()["failed"].as_u64(), Some(0));

    app.post("/api/v1/push/unsubscribe")
        .header("X-API-Key", &admin_key)
        .json(json!({ "endpoint": format!("{push_endpoint}/admin") }))
        .await
        .assert_status(204);
    let tested_after = app.post("/api/v1/push/test").header("X-API-Key", &admin_key).await;
    tested_after.assert_ok();
    assert_eq!(tested_after.json()["sent"].as_u64(), Some(0));
}
