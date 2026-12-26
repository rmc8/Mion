use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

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

fn app_with_env(envs: &[(&str, &str)]) -> Application {
    static NEXT_TEST: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_TEST.fetch_add(1, Ordering::SeqCst);
    let media_dir: PathBuf = std::env::temp_dir().join(format!("mion-media-test-{}-{id}", std::process::id()));
    let mut builder = app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("MEDIA_DIR", media_dir.to_string_lossy().to_string());
    for (key, value) in envs {
        builder = builder.with_env(*key, *value);
    }
    builder.create()
}

fn app_with_temp_media() -> Application {
    app_with_env(&[])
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

async fn subscribe_feed(app: &Application, key: &str, feed_url: &str) -> u64 {
    let podcast = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", key)
        .json(json!({ "rss_url": feed_url }))
        .await;
    podcast.assert_status(201);
    let podcast_id = podcast.json()["id"].as_u64().expect("podcast id");
    let episodes = app
        .get(format!("/api/v1/episodes?podcast_id={podcast_id}"))
        .header("X-API-Key", key)
        .await;
    episodes.assert_ok();
    episodes.json()[0]["id"].as_u64().expect("episode id")
}

async fn spawn_proxy_server() -> (String, String, std::sync::Arc<std::sync::Mutex<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback listener should bind");
    let addr = listener.local_addr().expect("listener should have local addr");
    let feed = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0">
          <channel>
            <title>Proxy Show</title>
            <item>
              <guid>ep-proxy-1</guid>
              <title>Proxy Episode</title>
              <enclosure url="http://{addr}/redirect.mp3" length="10" type="audio/mpeg" />
            </item>
          </channel>
        </rss>"#
    );
    let referer = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let referer_for_server = std::sync::Arc::clone(&referer);
    let audio = b"0123456789";
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let feed = feed.clone();
            let referer = std::sync::Arc::clone(&referer_for_server);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let request_line = req.lines().next().unwrap_or_default().to_string();
                let (status, content_type, extra, body): (&str, &str, String, Vec<u8>) = if request_line
                    .starts_with("GET /feed.xml ")
                {
                    ("200 OK", "application/rss+xml", String::new(), feed.into_bytes())
                } else if request_line.contains("/redirect.mp3") {
                    (
                        "302 Found",
                        "text/plain",
                        "Location: /ep?x=1\r\n".to_string(),
                        Vec::new(),
                    )
                } else if request_line.contains("/ep?x=1") || request_line.contains("/ep ") {
                    if let Some(value) = req.lines().find_map(|line| {
                        line.strip_prefix("Referer: ")
                            .or_else(|| line.strip_prefix("referer: "))
                    }) {
                        *referer.lock().unwrap() = value.trim().to_string();
                    }
                    if request_line.starts_with("HEAD ") {
                        (
                            "200 OK",
                            "audio/mpeg",
                            "Content-Length: 10\r\nAccept-Ranges: bytes\r\nETag: \"proxy-v1\"\r\n".to_string(),
                            Vec::new(),
                        )
                    } else if let Some(range) = req
                        .lines()
                        .find_map(|line| line.strip_prefix("Range: ").or_else(|| line.strip_prefix("range: ")))
                    {
                        let start = range
                            .trim()
                            .strip_prefix("bytes=")
                            .and_then(|spec| spec.split('-').next())
                            .and_then(|value| value.parse::<usize>().ok())
                            .unwrap_or(0);
                        let end = 5usize.min(audio.len() - 1);
                        (
                            "206 Partial Content",
                            "audio/mpeg",
                            format!(
                                "Content-Length: {}\r\nContent-Range: bytes {start}-{end}/10\r\nAccept-Ranges: bytes\r\nETag: \"proxy-v1\"\r\n",
                                end - start + 1
                            ),
                            audio[start..=end].to_vec(),
                        )
                    } else {
                        (
                            "200 OK",
                            "audio/mpeg",
                            "Content-Length: 10\r\nAccept-Ranges: bytes\r\nETag: \"proxy-v1\"\r\n".to_string(),
                            audio.to_vec(),
                        )
                    }
                } else {
                    (
                        "404 Not Found",
                        "text/plain",
                        "Content-Length: 2\r\n".to_string(),
                        b"no".to_vec(),
                    )
                };
                let header = format!("HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\n{extra}\r\n");
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket.write_all(&body).await;
            });
        }
    });
    (
        format!("http://{addr}/feed.xml"),
        format!("http://{addr}/redirect.mp3"),
        referer,
    )
}

#[laravel::test(app = app_with_temp_media)]
async fn media_proxy_should_relay_remote_audio_with_range_head_redirect_and_referer(app: Application) {
    let (feed_url, _, _referer) = spawn_proxy_server().await;
    let key = setup_admin(&app).await;
    let episode_id = subscribe_feed(&app, &key, &feed_url).await;

    let full = app
        .get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .await;
    full.assert_ok();
    assert_eq!(full.text(), "0123456789");
    assert_eq!(full.header("content-type"), Some("audio/mpeg"));

    let partial = app
        .get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .header("Range", "bytes=2-5")
        .await;
    partial.assert_status(206);
    assert_eq!(partial.text(), "2345");
    assert_eq!(partial.header("content-range"), Some("bytes 2-5/10"));

    let head = app
        .request(laravel::http::Method::HEAD, format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .await;
    head.assert_ok();
    assert_eq!(head.header("content-length"), Some("10"));
    assert!(head.text().is_empty());
}

#[laravel::test(app = app_with_proxy_referer)]
async fn media_proxy_should_send_configured_referer(app: Application) {
    let (feed_url, _, referer) = spawn_proxy_server().await;
    let key = setup_admin(&app).await;
    let episode_id = subscribe_feed(&app, &key, &feed_url).await;

    app.get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .await
        .assert_ok();
    assert_eq!(referer.lock().unwrap().as_str(), "https://mion.example/");
}

fn app_with_proxy_referer() -> Application {
    app_with_env(&[("MEDIA_PROXY_REFERER", "https://mion.example/")])
}

#[laravel::test(app = app_with_proxy_disabled)]
async fn media_proxy_can_fall_back_to_redirect(app: Application) {
    let (feed_url, audio_url, _) = spawn_proxy_server().await;
    let key = setup_admin(&app).await;
    let episode_id = subscribe_feed(&app, &key, &feed_url).await;

    let response = app
        .get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .await;
    assert_eq!(response.status().as_u16(), 302);
    assert_eq!(response.header("location"), Some(audio_url.as_str()));
}

fn app_with_proxy_disabled() -> Application {
    app_with_env(&[("MEDIA_PROXY_ENABLED", "false")])
}

fn fake_ffmpeg(log_path: &std::path::Path) -> PathBuf {
    let script = std::env::temp_dir().join(format!(
        "mion-fake-ffmpeg-{}-{}.sh",
        std::process::id(),
        log_path.file_name().and_then(|name| name.to_str()).unwrap_or("log")
    ));
    let content = format!(
        "#!/bin/sh\nprintf '%s ' \"$@\" >> '{log}'\nprintf '\\n' >> '{log}'\nlast=\"\"\nfor arg in \"$@\"; do last=\"$arg\"; done\nif [ \"$last\" = \"pipe:1\" ]; then\n  printf 'FAKE-MP3-DATA'\nelse\n  printf 'FAKE-MP3-DATA' > \"$last\"\nfi\n",
        log = log_path.display()
    );
    std::fs::write(&script, content).expect("write fake ffmpeg");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod fake ffmpeg");
    }
    script
}

#[laravel::test(app = app_with_transcode)]
async fn media_transcode_should_serve_quality_cache_range_and_pos(app: Application) {
    let log_path = std::env::temp_dir().join(format!("mion-ffmpeg-log-{}.txt", std::process::id()));
    let (feed_url, _audio_url) = spawn_media_server(b"0123456789").await;
    let key = setup_admin(&app).await;
    let episode_id = subscribe_feed(&app, &key, &feed_url).await;

    let capabilities = app.get("/api/v1/media/capabilities").header("X-API-Key", &key).await;
    capabilities.assert_ok();
    assert_eq!(capabilities.json()["transcode_enabled"], json!(true));
    assert_eq!(capabilities.json()["default_quality"], json!("original"));

    let transcoded = app
        .get(format!("/media/episodes/{episode_id}?quality=smooth"))
        .header("X-API-Key", &key)
        .await;
    transcoded.assert_ok();
    assert_eq!(transcoded.text(), "FAKE-MP3-DATA");
    assert_eq!(transcoded.header("content-type"), Some("audio/mpeg"));

    let cached_range = app
        .get(format!("/media/episodes/{episode_id}?quality=smooth"))
        .header("X-API-Key", &key)
        .header("Range", "bytes=2-5")
        .await;
    cached_range.assert_status(206);
    assert_eq!(cached_range.text(), "KE-M");
    assert_eq!(cached_range.header("content-range"), Some("bytes 2-5/13"));

    let streamed = app
        .get(format!("/media/episodes/{episode_id}?quality=standard&pos=30"))
        .header("X-API-Key", &key)
        .await;
    streamed.assert_ok();
    assert_eq!(streamed.text(), "FAKE-MP3-DATA");
    let log = std::fs::read_to_string(&log_path).unwrap_or_default();
    assert!(log.contains("-ss 30.000"), "log: {log}");
    assert!(log.contains("-ar 44100"), "log: {log}");
    assert!(log.contains("-b:a 96k"), "log: {log}");

    app.get(format!("/media/episodes/{episode_id}?quality=ultra"))
        .header("X-API-Key", &key)
        .await
        .assert_status(400);
    app.get(format!("/media/episodes/{episode_id}?pos=10"))
        .header("X-API-Key", &key)
        .await
        .assert_status(400);
}

fn app_with_transcode() -> Application {
    let log_path = std::env::temp_dir().join(format!("mion-ffmpeg-log-{}.txt", std::process::id()));
    let script = fake_ffmpeg(&log_path);
    app_with_env(&[
        ("AUDIO_TRANSCODE_ENABLED", "true"),
        ("FFMPEG_BINARY", script.to_string_lossy().as_ref()),
    ])
}

#[laravel::test(app = app_with_temp_media)]
async fn media_transcode_should_be_disabled_by_default(app: Application) {
    let (feed_url, _audio_url) = spawn_media_server(b"0123456789").await;
    let key = setup_admin(&app).await;
    let episode_id = subscribe_feed(&app, &key, &feed_url).await;

    let response = app
        .get(format!("/media/episodes/{episode_id}?quality=smooth"))
        .header("X-API-Key", &key)
        .await;
    response.assert_status(400);
    assert_eq!(response.json()["error_code"], json!("TRANSCODE_DISABLED"));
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

#[laravel::test(app = app_with_temp_media)]
async fn download_stats_should_aggregate_recorded_downloads(app: Application) {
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
    let episode_id = episodes.json()[0]["id"].as_u64().expect("episode id");

    app.post(format!("/api/v1/episodes/{episode_id}/download"))
        .header("X-API-Key", &key)
        .header("X-Mion-Client", "mobile")
        .await
        .assert_status(201);

    let stats = app
        .get("/api/v1/stats/downloads?days=7")
        .header("X-API-Key", &key)
        .await;
    stats.assert_ok();
    let body = stats.json();
    assert_eq!(body["total"], json!(1));
    assert_eq!(body["completed"], json!(1));
    assert_eq!(body["failed"], json!(0));
    assert_eq!(body["total_bytes"], json!(10));
    assert_eq!(body["by_client"][0]["client"], json!("mobile"));
    assert_eq!(body["by_podcast"][0]["podcast_id"], json!(podcast_id));
    assert_eq!(body["by_podcast"][0]["count"], json!(1));
    assert_eq!(body["by_day"][0]["bytes"], json!(10));
    assert_eq!(body["recent"][0]["episode_id"], json!(episode_id));
    assert_eq!(body["recent"][0]["episode_title"], json!("Range Episode"));
    assert_eq!(body["recent"][0]["client"], json!("mobile"));
}
