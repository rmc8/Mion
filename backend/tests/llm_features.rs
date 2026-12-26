use std::sync::atomic::{AtomicUsize, Ordering};

use app::models::EpisodeTranscript;
use laravel::model::create;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn app_with_private_urls() -> Application {
    static NEXT_TEST: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_TEST.fetch_add(1, Ordering::SeqCst);
    let data_dir = std::env::temp_dir().join(format!("mion-llm-test-{}-{id}", std::process::id()));
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("DATA_DIR", data_dir.to_string_lossy().to_string())
        .with_env("MEDIA_DIR", data_dir.join("media").to_string_lossy().to_string())
        .create()
}

fn find_header_end(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|window| window == b"\r\n\r\n")
}

async fn spawn_mock_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
    let addr = listener.local_addr().expect("addr");
    let feed = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
  <channel>
    <title>LLM Show</title>
    <item>
      <guid>ep-llm-1</guid>
      <title>Episode For LLM</title>
      <enclosure url="http://{addr}/audio.mp3" length="10" type="audio/mpeg" />
      <itunes:duration>120</itunes:duration>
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
                let mut raw = Vec::new();
                let mut buf = [0u8; 8192];
                let mut header_end = None;
                while header_end.is_none() {
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    raw.extend_from_slice(&buf[..n]);
                    header_end = find_header_end(&raw);
                }
                let end = header_end.unwrap();
                let headers = String::from_utf8_lossy(&raw[..end]).to_string();
                let request_line = headers.lines().next().unwrap_or_default().to_string();
                let content_length = headers
                    .lines()
                    .find_map(|line| {
                        let (key, value) = line.split_once(':')?;
                        key.trim()
                            .eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                while raw.len() < end + 4 + content_length {
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                }
                let body = String::from_utf8_lossy(&raw[end + 4..]).to_string();
                let (ct, payload): (&str, String) = if request_line.starts_with("GET /feed.xml ") {
                    ("application/rss+xml", feed.clone())
                } else if request_line.contains("GET /audio.mp3") {
                    ("audio/mpeg", "0123456789".to_string())
                } else if request_line.starts_with("POST /v1/chat/completions") {
                    let content = if body.contains("detect advertisements") {
                        r#"[{"start_time":10.0,"end_time":20.0,"title":"Sponsor read"}]"#.to_string()
                    } else {
                        "Mock LLM summary sentence one. Sentence two.".to_string()
                    };
                    (
                        "application/json",
                        json!({
                            "choices": [{ "message": { "role": "assistant", "content": content } }]
                        })
                        .to_string(),
                    )
                } else {
                    ("text/plain", "not found".to_string())
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket.write_all(payload.as_bytes()).await;
            });
        }
    });
    format!("http://{addr}")
}

#[laravel::test(app = app_with_private_urls)]
async fn llm_summary_and_skip_detection_should_use_configured_chat_provider(app: Application) -> laravel::Result<()> {
    let base = spawn_mock_server().await;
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

    let configured = app
        .patch("/api/v1/settings/server")
        .header("X-API-Key", &key)
        .json(json!({
            "embedding_provider": "openai_compatible",
            "embedding_api_key": "test-key",
            "embedding_base_url": format!("{base}/v1"),
            "embedding_model": "mock-model",
            "rag_provider": "openai_compatible",
            "rag_api_key": "test-key",
            "rag_base_url": format!("{base}/v1"),
            "rag_model": "mock-model"
        }))
        .await;
    configured.assert_ok();

    let podcast = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": format!("{base}/feed.xml") }))
        .await;
    podcast.assert_status(201);
    let podcast_id = podcast.json()["id"].as_u64().expect("podcast id");
    let episodes = app
        .get(format!("/api/v1/episodes?podcast_id={podcast_id}"))
        .header("X-API-Key", &key)
        .await;
    let episode_id = episodes.json()[0]["id"].as_u64().expect("episode id");

    let content = "Normal host conversation about podcasting and audio production in general. Another ordinary sentence about editing.";
    create!(EpisodeTranscript {
        episode_id,
        source: "test",
        content,
    })
    .await?;

    let summary = app
        .post(format!("/api/v1/episodes/{episode_id}/summary"))
        .header("X-API-Key", &key)
        .json(json!({ "method": "llm" }))
        .await;
    summary.assert_ok();
    assert_eq!(summary.json()["summary"]["method"], json!("llm"));
    assert!(
        summary.json()["summary"]["summary"]
            .as_str()
            .unwrap_or_default()
            .contains("Mock LLM summary")
    );

    let detected = app
        .post(format!("/api/v1/episodes/{episode_id}/skip-segments/detect"))
        .header("X-API-Key", &key)
        .await;
    detected.assert_ok();
    assert_eq!(detected.json()["llm"], json!(1));

    let segments = app
        .get(format!("/api/v1/episodes/{episode_id}/skip-segments"))
        .header("X-API-Key", &key)
        .await;
    segments.assert_ok();
    let list = segments.json()["segments"].as_array().cloned().unwrap_or_default();
    assert!(
        list.iter()
            .any(|segment| segment["source"] == "llm" && segment["title"] == "Sponsor read")
    );
    Ok(())
}
