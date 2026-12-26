use std::io::{Read as _, Write as _};
use std::net::TcpListener;

use laravel::testing::prelude::*;

const RSS_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Apple Resolved Show</title>
    <item>
      <guid>apple-ep-1</guid>
      <title>Resolved Episode</title>
      <enclosure url="https://cdn.example.com/apple.mp3" length="5000" type="audio/mpeg" />
    </item>
  </channel>
</rss>"#;

fn spawn_itunes_and_feed_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("loopback listener should bind");
    let addr = listener.local_addr().expect("listener should have local addr");
    let base = format!("http://{addr}");
    let server_base = base.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut buf = [0u8; 8192];
            let n = stream.read(&mut buf).unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]);
            let path = request
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("");
            let (content_type, body): (&str, String) = if path.starts_with("/lookup?id=123") {
                (
                    "application/json",
                    format!(
                        r#"{{"resultCount":1,"results":[{{"collectionId":123,"feedUrl":"{server_base}/feed.xml"}}]}}"#
                    ),
                )
            } else if path.starts_with("/lookup") {
                ("application/json", r#"{"resultCount":0,"results":[]}"#.to_string())
            } else {
                ("application/rss+xml", RSS_XML.to_string())
            };
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    base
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

fn app_with_itunes() -> Application {
    let base = spawn_itunes_and_feed_server();
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("ITUNES_API_URL", base)
        .create()
}

#[laravel::test(app = app_with_itunes)]
async fn apple_podcasts_url_should_resolve_to_its_rss_feed(app: Application) {
    let key = setup_admin(&app).await;

    let created = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": "https://podcasts.apple.com/us/podcast/some-show/id123" }))
        .await;
    created.assert_status(201);
    let podcast = created.json();
    assert_eq!(podcast["title"].as_str(), Some("Apple Resolved Show"));
    assert!(
        podcast["rss_url"]
            .as_str()
            .is_some_and(|url| url.ends_with("/feed.xml"))
    );

    let missing = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": "https://podcasts.apple.com/us/podcast/missing/id999" }))
        .await;
    missing.assert_status(400);
}
