use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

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

async fn spawn_mutable_rss_server() -> (String, Arc<Mutex<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback listener should bind");
    let addr = listener.local_addr().expect("listener should have local addr");
    let xml = Arc::new(Mutex::new(String::new()));
    let shared = Arc::clone(&xml);

    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let xml = Arc::clone(&shared);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let body = xml.lock().map(|value| value.clone()).unwrap_or_default();
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/rss+xml\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    });

    (format!("http://{addr}/feed.xml"), xml)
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
async fn new_episodes_should_auto_queue_for_subscribers(app: Application) {
    const XML_V1: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
    <rss version="2.0"><channel><title>Auto Queue Show</title>
      <item><guid>ep-1</guid><title>First Episode</title>
        <enclosure url="https://cdn.example.com/1.mp3" length="1000" type="audio/mpeg" />
      </item>
    </channel></rss>"#;
    const XML_V2: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
    <rss version="2.0"><channel><title>Auto Queue Show</title>
      <item><guid>ep-2</guid><title>New Episode</title>
        <enclosure url="https://cdn.example.com/2.mp3" length="1000" type="audio/mpeg" />
      </item>
      <item><guid>ep-1</guid><title>First Episode</title>
        <enclosure url="https://cdn.example.com/1.mp3" length="1000" type="audio/mpeg" />
      </item>
    </channel></rss>"#;

    let (feed_url, feed_xml) = spawn_mutable_rss_server().await;
    let key = setup_admin(&app).await;
    if let Ok(mut body) = feed_xml.lock() {
        body.push_str(XML_V1);
    }

    let created = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": feed_url }))
        .await;
    created.assert_status(201);
    let podcast_id = created.json()["id"].as_u64().expect("podcast id");

    app.patch(format!("/api/v1/podcasts/{podcast_id}/settings"))
        .header("X-API-Key", &key)
        .json(json!({ "auto_queue_mode": "append" }))
        .await
        .assert_ok();

    let queue_before = app.get("/api/v1/queue").header("X-API-Key", &key).await;
    queue_before.assert_ok();
    assert_eq!(queue_before.json()["items"].as_array().map(Vec::len), Some(0));

    if let Ok(mut body) = feed_xml.lock() {
        body.clear();
        body.push_str(XML_V2);
    }
    app.post(format!("/api/v1/podcasts/{podcast_id}/refresh"))
        .header("X-API-Key", &key)
        .await
        .assert_ok()
        .assert_json(json!({ "status": "updated", "added_episodes": 1 }));

    let queue_after = app.get("/api/v1/queue").header("X-API-Key", &key).await;
    queue_after.assert_ok();
    let items = queue_after.json();
    let items = items["items"].as_array().expect("queue items");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["episode"]["title"].as_str(), Some("New Episode"));

    app.post(format!("/api/v1/podcasts/{podcast_id}/refresh"))
        .header("X-API-Key", &key)
        .await
        .assert_ok()
        .assert_json(json!({ "status": "updated", "added_episodes": 0 }));
    let queue_again = app.get("/api/v1/queue").header("X-API-Key", &key).await;
    queue_again.assert_ok();
    assert_eq!(queue_again.json()["items"].as_array().map(Vec::len), Some(1));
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
        Some("YouTube episodes require YTDLP_ENABLED=true and yt-dlp on the host.")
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

async fn spawn_etag_mutable_rss_server() -> (String, Arc<Mutex<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback listener should bind");
    let addr = listener.local_addr().expect("listener should have local addr");
    let xml = Arc::new(Mutex::new(String::new()));
    let shared = Arc::clone(&xml);

    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let xml = Arc::clone(&shared);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
                let response = if req.contains("if-none-match: \"v1\"") {
                    "HTTP/1.1 304 Not Modified\r\nContent-Length: 0\r\n\r\n".to_string()
                } else {
                    let body = xml.lock().map(|value| value.clone()).unwrap_or_default();
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/rss+xml\r\nETag: \"v1\"\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    )
                };
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    });

    (format!("http://{addr}/feed.xml"), xml)
}

#[laravel::test(app = app_with_private_urls)]
async fn force_refresh_should_bypass_etag_and_backfill_person_metadata(app: Application) {
    const BEFORE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
    <rss version="2.0">
      <channel>
        <title>Backfill Radio</title>
        <item>
          <guid>bf-1</guid>
          <title>Episode One</title>
          <enclosure url="https://cdn.example.com/bf-1.mp3" length="1000" type="audio/mpeg" />
        </item>
      </channel>
    </rss>"#;
    const AFTER: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
    <rss version="2.0" xmlns:podcast="https://podcastindex.org/namespace/1.0">
      <channel>
        <title>Backfill Radio</title>
        <podcast:person role="host" href="https://example.com/alice">Alice</podcast:person>
        <item>
          <guid>bf-1</guid>
          <title>Episode One</title>
          <enclosure url="https://cdn.example.com/bf-1.mp3" length="1000" type="audio/mpeg" />
        </item>
      </channel>
    </rss>"#;

    let (feed_url, body) = spawn_etag_mutable_rss_server().await;
    *body.lock().expect("body lock") = BEFORE.to_string();
    let key = setup_admin(&app).await;

    let created = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": feed_url }))
        .await;
    created.assert_status(201);
    let podcast_id = created.json()["id"].as_u64().expect("podcast id");

    *body.lock().expect("body lock") = AFTER.to_string();

    app.post(format!("/api/v1/podcasts/{podcast_id}/refresh"))
        .header("X-API-Key", &key)
        .await
        .assert_ok()
        .assert_json(json!({ "status": "not_modified", "added_episodes": 0 }));
    let podcast = app
        .get(format!("/api/v1/podcasts/{podcast_id}"))
        .header("X-API-Key", &key)
        .await;
    podcast.assert_ok();
    assert_eq!(podcast.json()["podcast"]["persons"].as_array().map(Vec::len), Some(0));

    app.post(format!("/api/v1/podcasts/{podcast_id}/refresh?force=true"))
        .header("X-API-Key", &key)
        .await
        .assert_ok()
        .assert_json(json!({ "status": "updated", "added_episodes": 0 }));
    let podcast = app
        .get(format!("/api/v1/podcasts/{podcast_id}"))
        .header("X-API-Key", &key)
        .await;
    podcast.assert_ok();
    let persons = podcast.json()["podcast"]["persons"]
        .as_array()
        .expect("persons array")
        .clone();
    assert_eq!(persons.len(), 1);
    assert_eq!(persons[0]["name"].as_str(), Some("Alice"));
    assert_eq!(persons[0]["href"].as_str(), Some("https://example.com/alice"));
}

#[laravel::test(app = app_with_private_urls)]
async fn adaptive_refresh_should_schedule_and_stale_show_should_refetch(app: Application) {
    const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
    <rss version="2.0">
      <channel>
        <title>Weekly Radio</title>
        <item>
          <guid>weekly-2</guid>
          <title>Second Episode</title>
          <pubDate>Mon, 15 Jan 2024 00:00:00 GMT</pubDate>
          <enclosure url="https://cdn.example.com/weekly-2.mp3" length="1000" type="audio/mpeg" />
        </item>
        <item>
          <guid>weekly-1</guid>
          <title>First Episode</title>
          <pubDate>Mon, 08 Jan 2024 00:00:00 GMT</pubDate>
          <enclosure url="https://cdn.example.com/weekly-1.mp3" length="1000" type="audio/mpeg" />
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
    assert_eq!(created.json()["fetch_interval_seconds"].as_i64(), Some(86_400));
    assert!(created.json()["next_fetch_at"].is_string());
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    // A fresh podcast is not re-fetched when opened.
    let show = app
        .get(format!("/api/v1/podcasts/{podcast_id}"))
        .header("X-API-Key", &key)
        .await;
    show.assert_ok();
    assert_eq!(show.json()["refreshing"].as_bool(), Some(false));
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    // More than an hour after the last fetch, opening the podcast triggers a refresh.
    app.travel(std::time::Duration::from_secs(7_200));
    let show = app
        .get(format!("/api/v1/podcasts/{podcast_id}"))
        .header("X-API-Key", &key)
        .await;
    show.assert_ok();
    assert_eq!(show.json()["refreshing"].as_bool(), Some(false));
    assert_eq!(show.json()["podcast"]["fetch_interval_seconds"].as_i64(), Some(86_400));
    assert_eq!(hits.load(Ordering::SeqCst), 2);
}
