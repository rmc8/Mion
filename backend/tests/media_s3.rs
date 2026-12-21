use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn find_header_end(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|window| window == b"\r\n\r\n")
}

fn header_value<'a>(headers: &'a str, name: &str) -> Option<&'a str> {
    let prefix = format!("{}:", name.to_ascii_lowercase());
    headers.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case(prefix.trim_end_matches(':'))
            .then(|| value.trim())
    })
}

async fn read_request(socket: &mut TcpStream) -> Option<(String, String, Vec<u8>)> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let read = socket.read(&mut buf).await.ok()?;
        if read == 0 {
            return None;
        }
        raw.extend_from_slice(&buf[..read]);
        if let Some(header_end) = find_header_end(&raw) {
            let headers = String::from_utf8_lossy(&raw[..header_end]).to_string();
            if header_value(&headers, "expect").is_some_and(|value| value.eq_ignore_ascii_case("100-continue")) {
                let _ = socket.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").await;
            }
            let content_length = header_value(&headers, "content-length")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(0);
            let body_start = header_end + 4;
            while raw.len() < body_start + content_length {
                let read = socket.read(&mut buf).await.ok()?;
                if read == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..read]);
            }
            let body_end = (body_start + content_length).min(raw.len());
            let body = raw[body_start..body_end].to_vec();
            let request_line = headers.lines().next().unwrap_or("").to_string();
            return Some((headers, request_line, body));
        }
    }
}

async fn spawn_s3_mock() -> (String, Arc<Mutex<HashMap<String, Vec<u8>>>>, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind mock S3");
    let addr = listener.local_addr().expect("mock S3 addr");
    let objects: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::new(Mutex::new(HashMap::new()));
    let requests: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let objects_clone = Arc::clone(&objects);
    let requests_clone = Arc::clone(&requests);

    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let objects = Arc::clone(&objects_clone);
            let requests = Arc::clone(&requests_clone);
            tokio::spawn(async move {
                let Some((headers, request_line, body)) = read_request(&mut socket).await else {
                    return;
                };
                let mut parts = request_line.split_whitespace();
                let method = parts.next().unwrap_or("");
                let target = parts.next().unwrap_or("/");
                let path = target.split('?').next().unwrap_or(target);
                let key = path.trim_start_matches('/').to_string();
                requests.lock().unwrap().push(format!("{method} {path}"));

                let mut head = String::new();
                let mut body_out: Vec<u8> = Vec::new();
                let mut status = "200 OK";

                match method {
                    "PUT" => {
                        let len = body.len();
                        objects.lock().unwrap().insert(key.clone(), body);
                        head.push_str(&format!("ETag: \"etag-{len}\"\r\n"));
                    }
                    "HEAD" => {
                        let map = objects.lock().unwrap();
                        if let Some(existing) = map.get(&key) {
                            head.push_str(&format!(
                                "ETag: \"etag-{}\"\r\nContent-Length: {}\r\nLast-Modified: Wed, 21 Oct 2015 07:28:00 GMT\r\nAccept-Ranges: bytes\r\n",
                                existing.len(),
                                existing.len()
                            ));
                        } else {
                            status = "404 Not Found";
                            head.push_str("Content-Length: 0\r\n");
                        }
                    }
                    "GET" => {
                        let map = objects.lock().unwrap();
                        if let Some(existing) = map.get(&key) {
                            let total = existing.len();
                            let etag = format!("ETag: \"etag-{}\"\r\n", total);
                            if let Some(range) = header_value(&headers, "range") {
                                let spec = range.trim_start_matches("bytes=");
                                let (start_s, end_s) = spec.split_once('-').unwrap_or((spec, ""));
                                let start: usize = start_s.parse().unwrap_or(0);
                                let end: usize = end_s
                                    .parse()
                                    .unwrap_or(total.saturating_sub(1))
                                    .min(total.saturating_sub(1));
                                if start >= total || start > end {
                                    status = "416 Range Not Satisfiable";
                                    head.push_str(&format!("Content-Range: bytes */{total}\r\nContent-Length: 0\r\n"));
                                } else {
                                    status = "206 Partial Content";
                                    body_out = existing[start..=end].to_vec();
                                    head.push_str(&format!(
                                        "{etag}Content-Range: bytes {start}-{end}/{total}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\n",
                                        body_out.len()
                                    ));
                                }
                            } else {
                                body_out = existing.clone();
                                head.push_str(&format!("{etag}Content-Length: {}\r\nAccept-Ranges: bytes\r\n", total));
                            }
                        } else {
                            status = "404 Not Found";
                            body_out = b"<?xml version=\"1.0\"?><Error><Code>NoSuchKey</Code></Error>".to_vec();
                            head.push_str(&format!("Content-Length: {}\r\n", body_out.len()));
                        }
                    }
                    "DELETE" => {
                        objects.lock().unwrap().remove(&key);
                        status = "204 No Content";
                        head.push_str("Content-Length: 0\r\n");
                    }
                    "POST" if target.contains("delete") => {
                        objects.lock().unwrap().clear();
                        body_out = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?><DeleteResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\"></DeleteResult>".to_vec();
                        head.push_str("Content-Type: application/xml\r\n");
                        head.push_str(&format!("Content-Length: {}\r\n", body_out.len()));
                    }
                    _ => {
                        status = "405 Method Not Allowed";
                        head.push_str("Content-Length: 0\r\n");
                    }
                }

                let response_head = format!("HTTP/1.1 {status}\r\n{head}\r\n");
                let _ = socket.write_all(response_head.as_bytes()).await;
                if !body_out.is_empty() {
                    let _ = socket.write_all(&body_out).await;
                }
            });
        }
    });

    (format!("http://{addr}"), objects, requests)
}

async fn spawn_media_server(audio: &'static [u8]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind media source");
    let addr = listener.local_addr().expect("media source addr");
    let rss = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0">
          <channel>
            <title>S3 Media Show</title>
            <item>
              <guid>ep-s3-1</guid>
              <title>S3 Episode</title>
              <enclosure url="http://{addr}/ep1.mp3" length="{}" type="audio/mpeg" />
            </item>
          </channel>
        </rss>"#,
        audio.len()
    )
    .into_bytes();

    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let rss = rss.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let (content_type, body): (&str, &[u8]) = if req.starts_with("GET /feed.xml ") {
                    ("application/rss+xml", rss.as_slice())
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

fn app_with_s3(endpoint: &str, media_dir: &std::path::Path, data_dir: &std::path::Path) -> Application {
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("MEDIA_DISK", "s3")
        .with_env("MEDIA_DIR", media_dir.to_string_lossy().to_string())
        .with_env("DATA_DIR", data_dir.to_string_lossy().to_string())
        .with_env("S3_ENDPOINT", endpoint)
        .with_env("S3_BUCKET", "test-bucket")
        .with_env("S3_REGION", "us-east-1")
        .with_env("S3_ACCESS_KEY_ID", "test-access")
        .with_env("S3_SECRET_ACCESS_KEY", "test-secret")
        .with_env("S3_PREFIX", "mion-media")
        .with_env("S3_ALLOW_HTTP", "true")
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
async fn s3_storage_should_download_stream_range_and_delete_media(_app: Application) {
    let (endpoint, objects, requests) = spawn_s3_mock().await;
    let audio = b"0123456789";
    let feed_url = spawn_media_server(audio).await;
    let suffix = std::process::id();
    let media_dir = std::env::temp_dir().join(format!("mion-s3-media-{suffix}"));
    let data_dir = std::env::temp_dir().join(format!("mion-s3-data-{suffix}"));
    let _ = std::fs::remove_dir_all(&media_dir);
    let _ = std::fs::remove_dir_all(&data_dir);
    let s3_app = app_with_s3(&endpoint, &media_dir, &data_dir);
    let key = setup_admin(&s3_app).await;

    let created = s3_app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": feed_url }))
        .await;
    created.assert_status(201);
    let podcast_id = created.json()["id"].as_u64().expect("podcast id");
    let episodes = s3_app
        .get(format!("/api/v1/episodes?podcast_id={podcast_id}"))
        .header("X-API-Key", &key)
        .await;
    episodes.assert_ok();
    let episode_id = episodes.json()[0]["id"].as_u64().expect("episode id");

    let downloaded = s3_app
        .post(format!("/api/v1/episodes/{episode_id}/download"))
        .header("X-API-Key", &key)
        .await;
    downloaded.assert_status(201);
    assert_eq!(
        downloaded.json()["local_path"].as_str(),
        Some(format!("podcasts/{podcast_id}/ep-{episode_id}.mp3").as_str())
    );

    {
        let map = objects.lock().unwrap();
        let object_key = format!("test-bucket/mion-media/podcasts/{podcast_id}/ep-{episode_id}.mp3");
        assert_eq!(map.get(&object_key).map(Vec::as_slice), Some(audio.as_slice()));
    }
    assert!(!media_dir.join("podcasts").exists());

    let full = s3_app
        .get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .await;
    full.assert_ok();
    assert_eq!(full.text(), "0123456789");
    let etag = full.header("etag").expect("etag header").to_string();

    let partial = s3_app
        .get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .header("Range", "bytes=2-5")
        .await;
    partial.assert_status(206);
    assert_eq!(partial.text(), "2345");
    assert_eq!(partial.header("content-range"), Some("bytes 2-5/10"));

    let if_range = s3_app
        .get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .header("Range", "bytes=0-3")
        .header("If-Range", &etag)
        .await;
    if_range.assert_status(206);
    assert_eq!(if_range.text(), "0123");

    let deleted = s3_app
        .delete(format!("/api/v1/episodes/{episode_id}/download"))
        .header("X-API-Key", &key)
        .await;
    deleted.assert_status(204);
    assert!(objects.lock().unwrap().is_empty());
    assert!(requests.lock().unwrap().iter().any(|line| line.starts_with("PUT ")));

    let _ = std::fs::remove_dir_all(&media_dir);
    let _ = std::fs::remove_dir_all(&data_dir);
}
