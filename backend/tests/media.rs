use std::path::PathBuf;

use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_media_server(audio: &'static [u8]) -> (String, String) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback listener should bind");
    let addr = listener.local_addr().expect("listener should have local addr");

    let rss = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0">
          <channel>
            <title>Range Test Show</title>
            <item>
              <guid>ep-range-1</guid>
              <title>Range Episode</title>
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

    (format!("http://{addr}/feed.xml"), format!("http://{addr}/ep1.mp3"))
}

fn app_with_temp_media() -> Application {
    let media_dir: PathBuf = std::env::temp_dir().join(format!("mion-media-test-{}", std::process::id()));
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("MEDIA_DIR", media_dir.to_string_lossy().to_string())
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

#[laravel::test(app = app_with_temp_media)]
async fn media_download_should_serve_ranges_if_range_and_head_per_rfc9110(app: Application) {
    let (feed_url, _audio_url) = spawn_media_server(b"0123456789").await;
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
    episodes.assert_ok();
    let episode_id = episodes.json()[0]["id"].as_u64().expect("episode id");

    app.post(format!("/api/v1/episodes/{episode_id}/download"))
        .header("X-API-Key", &key)
        .await
        .assert_status(201);

    let usage = app.get("/api/v1/storage/usage").header("X-API-Key", &key).await;
    usage.assert_ok();
    assert_eq!(usage.json()["total_bytes"].as_i64(), Some(10));

    let full = app
        .get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .await;
    full.assert_ok();
    assert_eq!(full.text(), "0123456789");
    let etag = full.header("etag").expect("etag header should be present").to_string();

    let partial = app
        .get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .header("Range", "bytes=2-5")
        .await;
    partial.assert_status(206);
    assert_eq!(partial.text(), "2345");
    assert_eq!(partial.header("content-range"), Some("bytes 2-5/10"));

    let open_end = app
        .get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .header("Range", "bytes=7-")
        .await;
    open_end.assert_status(206);
    assert_eq!(open_end.text(), "789");

    let suffix = app
        .get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .header("Range", "bytes=-2")
        .await;
    suffix.assert_status(206);
    assert_eq!(suffix.text(), "89");

    app.get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .header("Range", "bytes=20-")
        .await
        .assert_status(416);

    let if_range_match = app
        .get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .header("Range", "bytes=0-3")
        .header("If-Range", &etag)
        .await;
    if_range_match.assert_status(206);
    assert_eq!(if_range_match.text(), "0123");

    let if_range_weak = app
        .get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .header("Range", "bytes=0-3")
        .header("If-Range", format!("W/{etag}"))
        .await;
    if_range_weak.assert_ok();
    assert_eq!(if_range_weak.text(), "0123456789");

    app.delete(format!("/api/v1/episodes/{episode_id}/download"))
        .header("X-API-Key", &key)
        .await
        .assert_status(204);

    let after_delete = app.get("/api/v1/storage/usage").header("X-API-Key", &key).await;
    after_delete.assert_ok();
    assert_eq!(after_delete.json()["total_bytes"].as_i64(), Some(0));
}
