use std::sync::atomic::{AtomicUsize, Ordering};

use app::models::EpisodeTranscript;
use laravel::model::create;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn app_with_private_urls() -> Application {
    static NEXT_TEST: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_TEST.fetch_add(1, Ordering::SeqCst);
    let data_dir = std::env::temp_dir().join(format!("mion-summary-test-{}-{id}", std::process::id()));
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
    let addr = listener.local_addr().expect("local addr");
    let feed = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Summary Show</title>
    <item>
      <guid>ep-summary-1</guid>
      <title>Episode To Summarize</title>
      <enclosure url="http://{addr}/audio.mp3" length="10" type="audio/mpeg" />
    </item>
  </channel>
</rss>"#
    );
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let feed = feed.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let (content_type, body) = if req.starts_with("GET /feed.xml ") {
                    ("application/rss+xml", feed.into_bytes())
                } else {
                    ("audio/mpeg", b"0123456789".to_vec())
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket.write_all(&body).await;
            });
        }
    });
    format!("http://{addr}/feed.xml")
}

#[laravel::test(app = app_with_private_urls)]
async fn episode_summary_should_generate_extractively_and_fall_back_from_auto(app: Application) -> laravel::Result<()> {
    let feed_url = spawn_feed_server().await;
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
    let episode_id = episodes.json()[0]["id"].as_u64().expect("episode id");

    let empty = app
        .get(format!("/api/v1/episodes/{episode_id}/summary"))
        .header("X-API-Key", &key)
        .await;
    empty.assert_ok();
    assert!(empty.json()["summary"].is_null());

    let content = "Hosts introduce the episode and the main topic for today. A sponsor talks about discounts for a long time. They explain how podcast servers deliver audio streams to listeners. The episode closes with a quick recap and thanks.";
    create!(EpisodeTranscript {
        episode_id,
        source: "test",
        content,
    })
    .await?;

    let generated = app
        .post(format!("/api/v1/episodes/{episode_id}/summary"))
        .header("X-API-Key", &key)
        .json(json!({ "method": "extractive" }))
        .await;
    generated.assert_ok();
    let body = generated.json();
    assert_eq!(body["summary"]["method"], json!("extractive"));
    assert!(body["summary"]["model"].is_null());
    let text = body["summary"]["summary"].as_str().unwrap_or_default();
    assert!(!text.is_empty());

    let stored = app
        .get(format!("/api/v1/episodes/{episode_id}/summary"))
        .header("X-API-Key", &key)
        .await;
    stored.assert_ok();
    assert_eq!(stored.json()["summary"]["summary"].as_str(), Some(text));

    let auto = app
        .post(format!("/api/v1/episodes/{episode_id}/summary"))
        .header("X-API-Key", &key)
        .json(json!({ "method": "auto" }))
        .await;
    auto.assert_ok();
    assert_eq!(auto.json()["summary"]["method"], json!("extractive"));

    let llm = app
        .post(format!("/api/v1/episodes/{episode_id}/summary"))
        .header("X-API-Key", &key)
        .json(json!({ "method": "llm" }))
        .await;
    llm.assert_status(400);
    assert_eq!(llm.json()["error_code"], json!("LLM_NOT_CONFIGURED"));

    app.post(format!("/api/v1/episodes/{episode_id}/summary"))
        .header("X-API-Key", &key)
        .json(json!({ "method": "invalid" }))
        .await
        .assert_status(400);

    Ok(())
}
