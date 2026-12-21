use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_chapters_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback listener should bind");
    let addr = listener.local_addr().expect("local addr");
    let feed = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:podcast="https://podcastindex.org/namespace/1.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
  <channel>
    <title>Chapters Show</title>
    <item>
      <guid>ep-chapters-1</guid>
      <title>Episode With Ads</title>
      <enclosure url="http://{addr}/audio.mp3" length="100" type="audio/mpeg" />
      <itunes:duration>00:02:00</itunes:duration>
      <podcast:chapters url="http://{addr}/chapters.json" type="application/json+chapters" />
    </item>
  </channel>
</rss>"#
    );
    let chapters = r#"{
      "version": "1.2.0",
      "chapters": [
        { "startTime": 0, "title": "Intro" },
        { "startTime": 30, "title": "Sponsor message" },
        { "startTime": 90, "title": "Main topic" },
        { "startTime": 110, "title": "Outro" }
      ]
    }"#;
    let feed = Arc::new(feed);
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
                let (status, content_type, body) = if req.starts_with("GET /feed.xml ") {
                    ("200 OK", "application/rss+xml", feed.as_str().to_string())
                } else if req.starts_with("GET /chapters.json ") {
                    ("200 OK", "application/json+chapters", chapters.to_string())
                } else if req.starts_with("GET /audio.mp3 ") {
                    ("200 OK", "audio/mpeg", "0123456789".to_string())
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

fn app_with_private_urls() -> Application {
    static NEXT_TEST: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_TEST.fetch_add(1, Ordering::SeqCst);
    let data_dir = std::env::temp_dir().join(format!("mion-chapters-test-{}-{id}", std::process::id()));
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("DATA_DIR", data_dir.to_string_lossy().to_string())
        .with_env("MEDIA_DIR", data_dir.join("media").to_string_lossy().to_string())
        .create()
}

#[laravel::test(app = app_with_private_urls)]
async fn skip_segments_extract_ad_chapters(app: Application) {
    let feed_url = spawn_chapters_server().await;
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

    let podcast = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": feed_url }))
        .await;
    podcast.assert_status(201);
    let podcast_id = podcast.json()["id"].as_u64().expect("podcast id");
    let episodes = app
        .get(format!("/api/v1/episodes?podcast_id={podcast_id}"))
        .header("X-API-Key", &key)
        .await;
    episodes.assert_ok();
    let episode = &episodes.json()[0];
    let episode_id = episode["id"].as_u64().expect("episode id");
    assert_eq!(episode["chapters_type"].as_str(), Some("application/json+chapters"));

    let chapters = app
        .get(format!("/api/v1/episodes/{episode_id}/chapters"))
        .header("X-API-Key", &key)
        .await;
    chapters.assert_ok();
    assert_eq!(chapters.json()["chapters"].as_array().map(Vec::len), Some(4));

    let segments = app
        .get(format!("/api/v1/episodes/{episode_id}/skip-segments"))
        .header("X-API-Key", &key)
        .await;
    segments.assert_ok();
    let body = segments.json();
    let list = body["segments"].as_array().expect("segments");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["title"].as_str(), Some("Sponsor message"));
    assert_eq!(list[0]["category"].as_str(), Some("ad"));
    assert!((list[0]["start_time"].as_f64().unwrap_or_default() - 30.0).abs() < 1e-6);
    assert!((list[0]["end_time"].as_f64().unwrap_or_default() - 90.0).abs() < 1e-6);
}
