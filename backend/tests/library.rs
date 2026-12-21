use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use app::models::{ApiKey, User};
use app::support::auth::{API_KEY_PREFIX, generate_token};
use laravel::model::create;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const FEED_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Mion Radio</title>
    <description>Weekly podcast about Rust and self-hosting</description>
    <item>
      <guid>ep-001</guid>
      <title>Pilot &amp; Notes</title>
      <description>First launch story</description>
      <pubDate>Mon, 01 Jan 2024 00:00:00 GMT</pubDate>
      <enclosure url="https://cdn.example.com/pilot.mp3" length="50000" type="audio/mpeg" />
    </item>
    <item>
      <guid>ep-002</guid>
      <title>Rust Async Deep Dive</title>
      <description>Runtime internals explained</description>
      <pubDate>Mon, 08 Jan 2024 00:00:00 GMT</pubDate>
      <enclosure url="https://cdn.example.com/async.mp3" length="50000" type="audio/mpeg" />
    </item>
  </channel>
</rss>"#;

fn app_with_private_urls() -> Application {
    static NEXT_TEST: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_TEST.fetch_add(1, Ordering::SeqCst);
    let data_dir = std::env::temp_dir().join(format!("mion-library-test-{}-{id}", std::process::id()));
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("DATA_DIR", data_dir.to_string_lossy().to_string())
        .with_env("MEDIA_DIR", data_dir.join("media").to_string_lossy().to_string())
        .create()
}

async fn spawn_feed_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback listener should bind");
    let addr = listener.local_addr().expect("listener should have local addr");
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
                let body = if req.starts_with("GET /feed.xml") {
                    feed.as_str().to_string()
                } else {
                    String::new()
                };
                let status = if body.is_empty() { "404 Not Found" } else { "200 OK" };
                let content_type = if body.is_empty() {
                    "text/plain"
                } else {
                    "application/rss+xml"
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

async fn subscribe(app: &Application, key: &str) -> (u64, Vec<u64>) {
    let created = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", key)
        .json(json!({ "rss_url": spawn_feed_server().await }))
        .await;
    created.assert_status(201);
    let podcast_id = created.json()["id"].as_u64().expect("podcast id");
    let episodes = app
        .get(format!("/api/v1/episodes?podcast_id={podcast_id}"))
        .header("X-API-Key", key)
        .await;
    episodes.assert_ok();
    let episode_ids = episodes
        .json()
        .as_array()
        .expect("episodes array")
        .iter()
        .map(|episode| episode["id"].as_u64().expect("episode id"))
        .collect();
    (podcast_id, episode_ids)
}

#[laravel::test(app = app_with_private_urls)]
async fn library_search_finds_subscribed_podcasts_and_episodes(app: Application) {
    let key = setup_admin(&app).await;
    let (podcast_id, _) = subscribe(&app, &key).await;

    let response = app.get("/api/v1/library/search?q=Rust").header("X-API-Key", &key).await;
    response.assert_ok();
    let body = response.json();
    let podcasts = body["podcasts"].as_array().expect("podcasts array");
    let episodes = body["episodes"].as_array().expect("episodes array");
    assert_eq!(podcasts.len(), 1);
    assert_eq!(podcasts[0]["id"].as_u64(), Some(podcast_id));
    assert_eq!(episodes.len(), 1);
    assert_eq!(episodes[0]["title"].as_str(), Some("Rust Async Deep Dive"));
    assert_eq!(episodes[0]["podcast_title"].as_str(), Some("Mion Radio"));

    let by_title = app
        .get("/api/v1/library/search?q=Pilot")
        .header("X-API-Key", &key)
        .await;
    by_title.assert_ok();
    let body = by_title.json();
    assert_eq!(body["podcasts"].as_array().map(Vec::len), Some(0));
    assert_eq!(body["episodes"].as_array().map(Vec::len), Some(1));

    let empty = app.get("/api/v1/library/search?q=").header("X-API-Key", &key).await;
    empty.assert_status(400);

    let regular_key = create_regular_user_key().await;
    let empty_library = app
        .get("/api/v1/library/search?q=Rust")
        .header("X-API-Key", &regular_key)
        .await;
    empty_library.assert_ok();
    assert_eq!(empty_library.json()["podcasts"].as_array().map(Vec::len), Some(0));
    assert_eq!(empty_library.json()["episodes"].as_array().map(Vec::len), Some(0));
}

#[laravel::test(app = app_with_private_urls)]
async fn saved_searches_can_be_managed_and_queued(app: Application) {
    let key = setup_admin(&app).await;
    let (_, episode_ids) = subscribe(&app, &key).await;

    let created = app
        .post("/api/v1/saved-searches")
        .header("X-API-Key", &key)
        .json(json!({ "name": "Rust picks", "query": "Rust" }))
        .await;
    created.assert_status(201);
    let saved_id = created.json()["id"].as_u64().expect("saved search id");

    let listed = app.get("/api/v1/saved-searches").header("X-API-Key", &key).await;
    listed.assert_ok();
    assert_eq!(listed.json().as_array().map(Vec::len), Some(1));

    let queued = app
        .post(format!("/api/v1/saved-searches/{saved_id}/queue"))
        .header("X-API-Key", &key)
        .json(json!({ "mode": "append" }))
        .await;
    queued.assert_ok();
    assert_eq!(queued.json()["enqueued"].as_u64(), Some(1));
    let queue = app.get("/api/v1/queue").header("X-API-Key", &key).await;
    queue.assert_ok();
    let queue_json = queue.json();
    let items = queue_json["items"].as_array().expect("queue items");
    assert_eq!(items.len(), 1);
    assert!(episode_ids.contains(&items[0]["episode"]["id"].as_u64().expect("episode id")));

    app.delete(format!("/api/v1/saved-searches/{saved_id}"))
        .header("X-API-Key", &key)
        .await
        .assert_status(204);
    let listed_after = app.get("/api/v1/saved-searches").header("X-API-Key", &key).await;
    assert_eq!(listed_after.json().as_array().map(Vec::len), Some(0));
}

#[laravel::test(app = app_with_private_urls)]
async fn nfo_endpoints_export_media_center_metadata(app: Application) {
    let key = setup_admin(&app).await;
    let (podcast_id, episode_ids) = subscribe(&app, &key).await;
    let episode_id = episode_ids[0];

    let episode = app
        .get(format!("/api/v1/episodes/{episode_id}/nfo"))
        .header("X-API-Key", &key)
        .await;
    episode.assert_ok();
    assert!(
        episode
            .header("content-type")
            .is_some_and(|value| value.starts_with("application/xml"))
    );
    let xml = episode.text();
    assert!(xml.contains("<episodedetails>"), "{xml}");
    assert!(xml.contains("<showtitle>Mion Radio</showtitle>"), "{xml}");
    assert!(
        xml.contains("Pilot &amp; Notes") || xml.contains("Rust Async Deep Dive"),
        "{xml}"
    );
    assert!(xml.contains("<aired>2024-01-0"), "{xml}");
    assert!(
        xml.contains(&format!("<uniqueid>mion-{episode_id}</uniqueid>")),
        "{xml}"
    );

    let show = app
        .get(format!("/api/v1/podcasts/{podcast_id}/nfo"))
        .header("X-API-Key", &key)
        .await;
    show.assert_ok();
    let show_xml = show.text();
    assert!(show_xml.contains("<tvshow>"), "{show_xml}");
    assert!(show_xml.contains("<title>Mion Radio</title>"), "{show_xml}");
    assert!(
        show_xml.contains("Weekly podcast about Rust and self-hosting"),
        "{show_xml}"
    );

    let regular_key = create_regular_user_key().await;
    app.get(format!("/api/v1/episodes/{episode_id}/nfo"))
        .header("X-API-Key", &regular_key)
        .await
        .assert_status(404);
    app.get(format!("/api/v1/podcasts/{podcast_id}/nfo"))
        .header("X-API-Key", &regular_key)
        .await
        .assert_status(404);
    app.get("/api/v1/episodes/999999/nfo")
        .header("X-API-Key", &key)
        .await
        .assert_status(404);
}
