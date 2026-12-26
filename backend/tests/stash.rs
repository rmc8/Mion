use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn app_with_temp() -> Application {
    static NEXT_TEST: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_TEST.fetch_add(1, Ordering::SeqCst);
    let base: PathBuf = std::env::temp_dir().join(format!("mion-stash-test-{}-{id}", std::process::id()));
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("DATA_DIR", base.join("data").to_string_lossy().to_string())
        .with_env("MEDIA_DIR", base.join("media").to_string_lossy().to_string())
        .create()
}

async fn spawn_audio_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let (ct, body): (&str, &[u8]) = if req.starts_with("GET /audio.mp3 ") {
                    ("audio/mpeg", b"STASH-AUDIO")
                } else {
                    ("text/html", b"<html>watch page</html>")
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket.write_all(body).await;
            });
        }
    });
    format!("http://{addr}")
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

#[laravel::test(app = app_with_temp)]
async fn stash_should_download_direct_audio_and_include_it_in_feed(app: Application) {
    let base = spawn_audio_server().await;
    let key = setup_admin(&app).await;

    let created = app
        .post("/api/v1/stash")
        .header("X-API-Key", &key)
        .json(json!({ "url": format!("{base}/audio.mp3"), "title": "Later Episode" }))
        .await;
    created.assert_status(201);
    let item = created.json();
    assert_eq!(item["status"], json!("completed"));
    assert_eq!(item["has_media"], json!(true));
    assert_eq!(item["file_size_bytes"], json!(11));
    let item_id = item["id"].as_u64().expect("stash id");

    let media = app
        .get(format!("/api/v1/stash/{item_id}/media"))
        .header("X-API-Key", &key)
        .await;
    media.assert_ok();
    assert_eq!(media.text(), "STASH-AUDIO");

    let listed = app.get("/api/v1/stash").header("X-API-Key", &key).await;
    listed.assert_ok();
    assert_eq!(listed.json().as_array().map(Vec::len), Some(1));

    let issued = app
        .post("/api/v1/feeds/downloaded/token")
        .header("X-API-Key", &key)
        .await;
    issued.assert_ok();
    let feed_path = path_from_url(issued.json()["feed_url"].as_str().expect("feed_url"));
    let feed = app.get(&feed_path).await;
    feed.assert_ok();
    let xml = feed.text();
    assert!(xml.contains("Later Episode"), "{xml}");
    assert!(xml.contains(&format!("mion-stash-{item_id}")), "{xml}");
    let marker = "enclosure url=\"";
    let start = xml.find(marker).expect("enclosure url") + marker.len();
    let end = xml[start..].find('"').expect("quote") + start;
    let enclosure = path_from_url(&xml[start..end]);
    let audio = app.get(&enclosure).await;
    audio.assert_ok();
    assert_eq!(audio.text(), "STASH-AUDIO");

    app.delete(format!("/api/v1/stash/{item_id}"))
        .header("X-API-Key", &key)
        .await
        .assert_status(204);
    let after = app.get("/api/v1/stash").header("X-API-Key", &key).await;
    after.assert_ok();
    assert_eq!(after.json().as_array().map(Vec::len), Some(0));
}

#[laravel::test(app = app_with_temp)]
async fn stash_should_keep_failed_items_for_retry(app: Application) {
    let base = spawn_audio_server().await;
    let key = setup_admin(&app).await;

    let created = app
        .post("/api/v1/stash")
        .header("X-API-Key", &key)
        .json(json!({ "url": format!("{base}/watch") }))
        .await;
    created.assert_status(201);
    let body = created.json();
    assert_eq!(body["status"], json!("failed"));
    assert_eq!(body["has_media"], json!(false));
    let item_id = body["id"].as_u64().expect("stash id");

    let retried = app
        .post(format!("/api/v1/stash/{item_id}/retry"))
        .header("X-API-Key", &key)
        .await;
    retried.assert_ok();
    assert_eq!(retried.json()["status"], json!("failed"));

    app.get("/api/v1/stash")
        .header("X-API-Key", &key)
        .header("X-API-Key", &key)
        .await
        .assert_ok();
}
