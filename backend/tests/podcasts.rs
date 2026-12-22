use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_rss_server(xml: &'static str) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback listener should bind");
    let addr = listener.local_addr().expect("listener should have local addr");
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = Arc::clone(&hits);

    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let hits = Arc::clone(&hits_clone);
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

    (format!("http://{addr}/feed.xml"), hits)
}

fn app_with_private_urls() -> Application {
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .create()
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

#[laravel::test]
async fn create_podcast_should_block_private_urls_by_default(app: Application) {
    let key = setup_admin(&app).await;

    app.post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": "http://127.0.0.1:9999/feed.xml" }))
        .await
        .assert_status(400);
}

#[laravel::test(app = app_with_private_urls)]
async fn podcast_lifecycle_should_subscribe_refresh_304_update_settings_and_unsubscribe(app: Application) {
    const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
    <rss version="2.0" xmlns:media="http://search.yahoo.com/mrss/">
      <channel>
        <title>Mion Radio</title>
        <description><![CDATA[<p>Weekly <b>podcast</b></p>]]></description>
        <item>
          <guid>ep-001</guid>
          <title>Pilot Episode</title>
          <enclosure url="https://cdn.example.com/pilot.mp3" length="50000" type="audio/mpeg" />
          <media:content url="https://cdn.example.com/pilot-alt.mp3" type="audio/mpeg" />
        </item>
      </channel>
    </rss>"#;

    let (feed_url, hits) = spawn_rss_server(XML).await;
    let key = setup_admin(&app).await;

    let created = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": feed_url }))
        .await;
    created.assert_status(201);
    let podcast_id = created.json()["id"].as_u64().expect("podcast id");

    assert_eq!(hits.load(Ordering::SeqCst), 1);

    let episodes = app
        .get(format!("/api/v1/episodes?podcast_id={podcast_id}&q=Pilot"))
        .header("X-API-Key", &key)
        .await;
    episodes.assert_ok();
    assert_eq!(episodes.json().as_array().expect("episodes array").len(), 1);
    assert_eq!(
        episodes.json()[0]["audio_url"].as_str(),
        Some("https://cdn.example.com/pilot.mp3")
    );

    app.post(format!("/api/v1/podcasts/{podcast_id}/refresh"))
        .header("X-API-Key", &key)
        .await
        .assert_ok()
        .assert_json(json!({ "status": "not_modified", "added_episodes": 0 }));

    let settings = app
        .patch(format!("/api/v1/podcasts/{podcast_id}/settings"))
        .header("X-API-Key", &key)
        .json(json!({
            "auto_download": true,
            "auto_queue_mode": "play_next",
            "playback_speed": 1.5,
            "skip_intro_seconds": 30,
            "skip_outro_seconds": 45,
            "min_duration_seconds": 60,
            "max_duration_seconds": 3600,
            "keep_latest": 2,
            "auto_cleanup_days": 30,
            "exclude_keywords": "trailer, 予告"
        }))
        .await;
    settings.assert_ok();
    assert_eq!(settings.json()["auto_queue_mode"].as_str(), Some("play_next"));
    assert_eq!(settings.json()["playback_speed"].as_f64(), Some(1.5));
    assert_eq!(settings.json()["skip_intro_seconds"].as_i64(), Some(30));
    assert_eq!(settings.json()["min_duration_seconds"].as_i64(), Some(60));
    assert_eq!(settings.json()["max_duration_seconds"].as_i64(), Some(3600));
    assert_eq!(settings.json()["keep_latest"].as_i64(), Some(2));
    assert_eq!(settings.json()["auto_cleanup_days"].as_i64(), Some(30));
    assert_eq!(settings.json()["exclude_keywords"].as_str(), Some("trailer, 予告"));

    let episodes_after = app
        .get(format!("/api/v1/episodes?podcast_id={podcast_id}&q=Pilot"))
        .header("X-API-Key", &key)
        .await;
    episodes_after.assert_ok();
    assert_eq!(episodes_after.json()[0]["podcast_speed"].as_f64(), Some(1.5));

    app.delete(format!("/api/v1/subscriptions/{podcast_id}"))
        .header("X-API-Key", &key)
        .await
        .assert_status(204);

    app.get(format!("/api/v1/podcasts/{podcast_id}"))
        .header("X-API-Key", &key)
        .await
        .assert_status(404);
}

#[laravel::test(app = app_with_private_urls)]
async fn youtube_atom_feed_should_store_video_episodes_and_reject_downloads(app: Application) {
    const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
    <feed xmlns:yt="http://www.youtube.com/xml/schemas/2015" xmlns="http://www.w3.org/2005/Atom">
      <title>YouTube Channel</title>
      <entry>
        <id>yt:video:dQw4w9WgXcQ</id>
        <yt:videoId>dQw4w9WgXcQ</yt:videoId>
        <title>Sample Video</title>
        <link rel="alternate" href="https://www.youtube.com/watch?v=dQw4w9WgXcQ" />
      </entry>
    </feed>"#;

    let (feed_url, _) = spawn_rss_server(XML).await;
    let key = setup_admin(&app).await;
    let created = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": feed_url }))
        .await;
    created.assert_status(201);
    let podcast_id = created.json()["id"].as_u64().expect("podcast id");

    let episodes = app
        .get(format!("/api/v1/episodes?podcast_id={podcast_id}"))
        .header("X-API-Key", &key)
        .await;
    episodes.assert_ok();
    let episode = &episodes.json()[0];
    assert_eq!(episode["media_type"].as_str(), Some("video/youtube"));
    assert_eq!(
        episode["audio_url"].as_str(),
        Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
    );
    let episode_id = episode["id"].as_u64().expect("episode id");

    let download = app
        .post(format!("/api/v1/episodes/{episode_id}/download"))
        .header("X-API-Key", &key)
        .await;
    download.assert_status(400);
    assert_eq!(
        download.json()["message"].as_str(),
        Some("YouTube episodes cannot be downloaded.")
    );

    let transcribe = app
        .post(format!("/api/v1/episodes/{episode_id}/transcribe"))
        .header("X-API-Key", &key)
        .await;
    transcribe.assert_status(400);
    assert_eq!(
        transcribe.json()["message"].as_str(),
        Some("Transcription is not supported for video episodes.")
    );
}
