use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use app::models::EpisodeSkipSegment;
use laravel::model::create;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn app_with_env(envs: &[(&str, &str)]) -> Application {
    static NEXT_TEST: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_TEST.fetch_add(1, Ordering::SeqCst);
    let base: PathBuf = std::env::temp_dir().join(format!("mion-cut-test-{}-{id}", std::process::id()));
    let mut builder = app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("DATA_DIR", base.join("data").to_string_lossy().to_string())
        .with_env("MEDIA_DIR", base.join("media").to_string_lossy().to_string());
    for (key, value) in envs {
        builder = builder.with_env(*key, *value);
    }
    builder.create()
}

fn fake_ffmpeg() -> PathBuf {
    let script = std::env::temp_dir().join(format!("mion-fake-cut-ffmpeg-{}.sh", std::process::id()));
    let content =
        "#!/bin/sh\nlast=\"\"\nfor arg in \"$@\"; do last=\"$arg\"; done\nprintf 'CUT-MP3-DATA' > \"$last\"\n";
    std::fs::write(&script, content).expect("write fake ffmpeg");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod fake ffmpeg");
    }
    script
}

async fn spawn_feed_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let feed = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
  <channel>
    <title>Cut Show</title>
    <item>
      <guid>ep-cut-1</guid>
      <title>Episode With Ads</title>
      <enclosure url="http://{addr}/audio.mp3" length="10" type="audio/mpeg" />
      <itunes:duration>01:00</itunes:duration>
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
                let (ct, body): (&str, Vec<u8>) = if req.starts_with("GET /feed.xml ") {
                    ("application/rss+xml", feed.into_bytes())
                } else {
                    ("audio/mpeg", b"0123456789".to_vec())
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket.write_all(&body).await;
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

async fn create_episode(app: &Application, key: &str) -> (u64, u64) {
    let feed_url = spawn_feed_server().await;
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
    let episode_id = episodes.json()[0]["id"].as_u64().expect("episode id");
    (podcast_id, episode_id)
}

fn app_with_cut() -> Application {
    let script = fake_ffmpeg();
    app_with_env(&[
        ("AUDIO_CUT_ENABLED", "true"),
        ("FFMPEG_BINARY", script.to_string_lossy().as_ref()),
    ])
}

#[laravel::test(app = app_with_cut)]
async fn cut_redistribution_should_generate_and_serve_cut_audio_for_cut_mode(app: Application) -> laravel::Result<()> {
    let key = setup_admin(&app).await;
    let (podcast_id, episode_id) = create_episode(&app, &key).await;
    create!(EpisodeSkipSegment {
        episode_id,
        start_time: 10.0,
        end_time: 20.0,
        category: "ad",
        title: "Ad 1",
        source: "test",
    })
    .await?;
    create!(EpisodeSkipSegment {
        episode_id,
        start_time: 30.0,
        end_time: 40.0,
        category: "ad",
        title: "Ad 2",
        source: "test",
    })
    .await?;

    app.patch(format!("/api/v1/podcasts/{podcast_id}/processing"))
        .header("X-API-Key", &key)
        .json(json!({ "processing_mode": "cut" }))
        .await
        .assert_ok();

    let generated = app
        .post(format!("/api/v1/episodes/{episode_id}/cut"))
        .header("X-API-Key", &key)
        .await;
    generated.assert_ok();
    assert_eq!(generated.json()["ready"], json!(true));
    assert_eq!(generated.json()["bytes"], json!(12));

    let media = app
        .get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .await;
    media.assert_ok();
    assert_eq!(media.text(), "CUT-MP3-DATA");
    Ok(())
}

#[laravel::test(app = app_with_temp)]
async fn cut_redistribution_should_be_disabled_by_default(app: Application) -> laravel::Result<()> {
    let key = setup_admin(&app).await;
    let (_podcast_id, episode_id) = create_episode(&app, &key).await;
    let response = app
        .post(format!("/api/v1/episodes/{episode_id}/cut"))
        .header("X-API-Key", &key)
        .await;
    response.assert_status(400);
    assert_eq!(response.json()["error_code"], json!("AUDIO_CUT_DISABLED"));
    Ok(())
}

fn app_with_temp() -> Application {
    app_with_env(&[])
}
