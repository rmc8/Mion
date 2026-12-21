use std::sync::atomic::{AtomicUsize, Ordering};

use laravel::testing::prelude::*;
use serde_json::json;

fn spawn_podcast_index_server() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("loopback listener should bind");
    let addr = listener.local_addr().expect("local addr");
    let body = r#"{
      "status": "true",
      "feeds": [
        {
          "id": 123,
          "title": "Rust Show",
          "url": "https://example.com/rust.xml",
          "originalUrl": "https://example.com/rust.xml",
          "author": "Rustacean",
          "description": "A show about Rust",
          "artwork": "https://example.com/art.jpg",
          "language": "en",
          "categories": { "Technology": "Technology" },
          "episodeCount": 42
        }
      ]
    }"#;
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buf = [0u8; 8192];
            let n = std::io::Read::read(&mut stream, &mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let (status, content_type, response_body) = if req.starts_with("GET /search/byterm?")
                && req.to_ascii_lowercase().contains("x-auth-key: test-key")
                && req.to_ascii_lowercase().contains("x-auth-date:")
                && req.to_ascii_lowercase().contains("authorization:")
            {
                ("200 OK", "application/json", body.to_string())
            } else {
                ("400 Bad Request", "text/plain", "bad request".to_string())
            };
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
                response_body.len()
            );
            let _ = std::io::Write::write_all(&mut stream, response.as_bytes());
        }
    });
    format!("http://{addr}")
}

fn app_with_podcast_index() -> Application {
    static NEXT_TEST: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_TEST.fetch_add(1, Ordering::SeqCst);
    let data_dir = std::env::temp_dir().join(format!("mion-podcastindex-test-{}-{id}", std::process::id()));
    let api_url = spawn_podcast_index_server();
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("DATA_DIR", data_dir.to_string_lossy().to_string())
        .with_env("MEDIA_DIR", data_dir.join("media").to_string_lossy().to_string())
        .with_env("PODCASTINDEX_KEY", "test-key")
        .with_env("PODCASTINDEX_SECRET", "test-secret")
        .with_env("PODCASTINDEX_API_URL", api_url)
        .create()
}

#[laravel::test(app = app_with_podcast_index)]
async fn podcast_index_config_and_search(app: Application) {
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

    let config = app
        .get("/api/v1/podcasts/podcastindex/config")
        .header("X-API-Key", &key)
        .await;
    config.assert_ok();
    assert_eq!(config.json()["enabled"].as_bool(), Some(true));

    let search = app
        .get("/api/v1/podcasts/podcastindex/search?q=rust&limit=5")
        .header("X-API-Key", &key)
        .await;
    search.assert_ok();
    let results = search.json();
    let results = results.as_array().expect("results array");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["title"].as_str(), Some("Rust Show"));
    assert_eq!(results[0]["rss_url"].as_str(), Some("https://example.com/rust.xml"));

    let empty = app
        .get("/api/v1/podcasts/podcastindex/search?q=")
        .header("X-API-Key", &key)
        .await;
    empty.assert_status(400);
}
