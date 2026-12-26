use std::path::PathBuf;

use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_media_server(audio: &'static [u8]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback listener should bind");
    let addr = listener.local_addr().expect("listener should have local addr");
    let rss = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0">
          <channel>
            <title>Feed Export Show</title>
            <description>Downloaded feed test</description>
            <item>
              <guid>ep-feed-1</guid>
              <title>Downloaded Episode</title>
              <description><![CDATA[<p>Episode <b>body</b></p>]]></description>
              <pubDate>Mon, 01 Jan 2024 00:00:00 GMT</pubDate>
              <enclosure url="http://{addr}/ep1.mp3" length="{}" type="audio/mpeg" />
            </item>
          </channel>
        </rss>"#,
        audio.len()
    );
    let rss_bytes = rss.into_bytes();

    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let rss_bytes = rss_bytes.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let (content_type, body) = if req.starts_with("GET /feed.xml ") {
                    ("application/rss+xml", rss_bytes.as_slice())
                } else {
                    ("audio/mpeg", audio)
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nETag: \"src-v1\"\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket.write_all(body).await;
            });
        }
    });

    format!("http://{addr}/feed.xml")
}

fn app_with_temp_media() -> Application {
    static NEXT_TEST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let id = NEXT_TEST.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let base: PathBuf = std::env::temp_dir().join(format!("mion-feeds-test-{}-{id}", std::process::id()));
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("DATA_DIR", base.join("data").to_string_lossy().to_string())
        .with_env("MEDIA_DIR", base.join("media").to_string_lossy().to_string())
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

fn path_from_url(url: &str) -> String {
    let marker = "/api/v1/";
    let index = url.find(marker).expect("url should contain API path");
    url[index..].to_string()
}

#[laravel::test(app = app_with_temp_media)]
async fn downloaded_feed_should_issue_token_and_stream_items(app: Application) {
    let feed_url = spawn_media_server(b"0123456789").await;
    let key = setup_admin(&app).await;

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
    let episode_id = episodes.json()[0]["id"].as_u64().expect("episode id");

    app.post(format!("/api/v1/episodes/{episode_id}/download"))
        .header("X-API-Key", &key)
        .await
        .assert_status(201);

    let issued = app
        .post("/api/v1/feeds/downloaded/token")
        .header("X-API-Key", &key)
        .await;
    issued.assert_ok();
    let feed_url = issued.json()["feed_url"]
        .as_str()
        .expect("feed_url should exist")
        .to_string();

    let feed = app.get(path_from_url(&feed_url)).await;
    feed.assert_ok();
    assert!(
        feed.header("content-type")
            .is_some_and(|value| value.starts_with("application/rss+xml"))
    );
    let xml = feed.text();
    assert!(xml.contains("<title>"), "{xml}");
    assert!(xml.contains("Feed Export Show"), "{xml}");
    assert!(xml.contains("Downloaded Episode"), "{xml}");
    assert!(xml.contains("Episode"), "{xml}");
    assert!(xml.contains("length=\"10\""), "{xml}");

    let marker = "enclosure url=\"";
    let start = xml.find(marker).expect("enclosure url") + marker.len();
    let end = xml[start..].find('"').expect("closing quote") + start;
    let enclosure_url = &xml[start..end];
    let media = app.get(path_from_url(enclosure_url)).await;
    media.assert_ok();
    assert_eq!(media.text(), "0123456789");

    // Rotation invalidates the previous feed token.
    let issued_again = app
        .post("/api/v1/feeds/downloaded/token")
        .header("X-API-Key", &key)
        .await;
    issued_again.assert_ok();
    app.get(path_from_url(&feed_url)).await.assert_status(404);

    app.get("/api/v1/feeds/downloaded/not-a-token.xml")
        .await
        .assert_status(404);
}

#[laravel::test(app = app_with_temp_media)]
async fn processing_mode_and_processed_feed_filter_should_hide_unprocessed_episodes(app: Application) {
    let feed_url = spawn_media_server(b"0123456789").await;
    let key = setup_admin(&app).await;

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
    let episode_id = episodes.json()[0]["id"].as_u64().expect("episode id");

    app.post(format!("/api/v1/episodes/{episode_id}/download"))
        .header("X-API-Key", &key)
        .await
        .assert_status(201);

    let updated = app
        .patch(format!("/api/v1/podcasts/{podcast_id}/processing"))
        .header("X-API-Key", &key)
        .json(json!({
            "processing_mode": "mark_as_ad_chapters",
            "processed_feed_only": true,
            "skip_segments_enabled": false
        }))
        .await;
    updated.assert_ok();
    assert_eq!(updated.json()["processing_mode"], json!("mark_as_ad_chapters"));
    assert_eq!(updated.json()["processed_feed_only"], json!(true));
    assert_eq!(updated.json()["skip_segments_enabled"], json!(false));

    let invalid = app
        .patch(format!("/api/v1/podcasts/{podcast_id}/processing"))
        .header("X-API-Key", &key)
        .json(json!({ "processing_mode": "nonsense" }))
        .await;
    invalid.assert_status(400);

    let invalid_regex = app
        .patch(format!("/api/v1/podcasts/{podcast_id}/processing"))
        .header("X-API-Key", &key)
        .json(json!({ "include_title_regex": "(unclosed" }))
        .await;
    invalid_regex.assert_status(400);

    let filters = app
        .patch(format!("/api/v1/podcasts/{podcast_id}/processing"))
        .header("X-API-Key", &key)
        .json(json!({
            "include_title_regex": "Episode",
            "include_description_regex": "body",
            "min_age_days": 1,
            "max_age_days": 36500
        }))
        .await;
    filters.assert_ok();
    assert_eq!(filters.json()["include_title_regex"], json!("Episode"));
    assert_eq!(filters.json()["include_description_regex"], json!("body"));
    assert_eq!(filters.json()["min_age_days"], json!(1));
    assert_eq!(filters.json()["max_age_days"], json!(36500));

    let issued = app
        .post("/api/v1/feeds/downloaded/token")
        .header("X-API-Key", &key)
        .await;
    issued.assert_ok();
    let feed_url = issued.json()["feed_url"]
        .as_str()
        .expect("feed_url should exist")
        .to_string();
    let feed_path = path_from_url(&feed_url);

    let before = app.get(&feed_path).await;
    before.assert_ok();
    assert!(!before.text().contains("Downloaded Episode"));

    let skip = app
        .get(format!("/api/v1/episodes/{episode_id}/skip-segments"))
        .header("X-API-Key", &key)
        .await;
    skip.assert_ok();
    assert_eq!(skip.json()["segments"].as_array().map(Vec::len), Some(0));

    app.post(format!("/api/v1/episodes/{episode_id}/skip-segments/detect"))
        .header("X-API-Key", &key)
        .await
        .assert_ok();

    let after = app.get(&feed_path).await;
    after.assert_ok();
    assert!(after.text().contains("Downloaded Episode"));
}

#[laravel::test(app = app_with_temp_media)]
async fn downloaded_feed_should_filter_by_podcast_and_tag(app: Application) {
    let first_feed = spawn_media_server(b"0123456789").await;
    let second_feed = spawn_media_server(b"abcdefghij").await;
    let key = setup_admin(&app).await;

    let first = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": first_feed }))
        .await;
    first.assert_status(201);
    let first_id = first.json()["id"].as_u64().expect("first podcast id");
    let second = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": second_feed }))
        .await;
    second.assert_status(201);
    let second_id = second.json()["id"].as_u64().expect("second podcast id");

    for podcast_id in [first_id, second_id] {
        let episodes = app
            .get(format!("/api/v1/episodes?podcast_id={podcast_id}"))
            .header("X-API-Key", &key)
            .await;
        let episode_id = episodes.json()[0]["id"].as_u64().expect("episode id");
        app.post(format!("/api/v1/episodes/{episode_id}/download"))
            .header("X-API-Key", &key)
            .await
            .assert_status(201);
    }

    let tag = app
        .post("/api/v1/tags")
        .header("X-API-Key", &key)
        .json(json!({ "name": "Commute" }))
        .await;
    assert!(
        tag.status().is_success(),
        "tag creation should succeed: status {}",
        tag.status()
    );
    let tag_id = tag.json()["id"].as_u64().expect("tag id");
    app.post(format!("/api/v1/podcasts/{first_id}/tags"))
        .header("X-API-Key", &key)
        .json(json!({ "name": "Commute" }))
        .await
        .assert_status(201);

    let issued = app
        .post("/api/v1/feeds/downloaded/token")
        .header("X-API-Key", &key)
        .await;
    issued.assert_ok();
    let feed_url = issued.json()["feed_url"].as_str().expect("feed_url").to_string();
    let feed_path = path_from_url(&feed_url);

    let unfiltered = app.get(&feed_path).await;
    assert_eq!(unfiltered.text().matches("<item>").count(), 2);

    let by_podcast = app.get(format!("{feed_path}?podcast_id={first_id}")).await;
    by_podcast.assert_ok();
    assert_eq!(by_podcast.text().matches("<item>").count(), 1);

    let other_podcast = app.get(format!("{feed_path}?podcast_id={second_id}")).await;
    assert_eq!(other_podcast.text().matches("<item>").count(), 1);

    let by_tag = app.get(format!("{feed_path}?tag_id={tag_id}")).await;
    by_tag.assert_ok();
    assert_eq!(by_tag.text().matches("<item>").count(), 1);

    let mismatched = app
        .get(format!("{feed_path}?podcast_id={second_id}&tag_id={tag_id}"))
        .await;
    assert_eq!(mismatched.text().matches("<item>").count(), 0);

    let unknown_tag = app.get(format!("{feed_path}?tag_id=999999")).await;
    unknown_tag.assert_status(404);
}
