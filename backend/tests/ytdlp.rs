use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use app::models::{Episode, Podcast};
use laravel::model::create;
use laravel::testing::prelude::*;

fn app_with_env(envs: &[(&str, &str)]) -> Application {
    static NEXT_TEST: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_TEST.fetch_add(1, Ordering::SeqCst);
    let base: PathBuf = std::env::temp_dir().join(format!("mion-ytdlp-test-{}-{id}", std::process::id()));
    let mut builder = app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("DATA_DIR", base.join("data").to_string_lossy().to_string())
        .with_env("MEDIA_DIR", base.join("media").to_string_lossy().to_string());
    for (key, value) in envs {
        builder = builder.with_env(*key, *value);
    }
    builder.create()
}

fn fake_ytdlp() -> PathBuf {
    let script = std::env::temp_dir().join(format!("mion-fake-ytdlp-{}.sh", std::process::id()));
    let content = "#!/bin/sh\nout=\"\"\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = \"-o\" ]; then shift; out=\"$1\"; fi\n  shift\ndone\nfile=$(printf '%s' \"$out\" | sed 's/%(ext)s/mp3/')\nprintf 'YTDLP-AUDIO' > \"$file\"\n";
    std::fs::write(&script, content).expect("write fake yt-dlp");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod fake yt-dlp");
    }
    script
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

async fn create_youtube_episode() -> laravel::Result<u64> {
    let podcast = create!(Podcast {
        rss_url: "https://www.youtube.com/feeds/videos.xml?channel_id=UC1234567890abcdefghijkl",
        title: "YouTube Show",
        is_shared: true,
    })
    .await?;
    let episode = create!(Episode {
        podcast_id: podcast.id,
        guid: "yt:video:testvideo1",
        title: "YouTube Video",
        audio_url: "http://127.0.0.1:9/watch?v=testvideo1",
        media_type: Some("video/youtube"),
    })
    .await?;
    Ok(episode.id)
}

fn app_with_ytdlp() -> Application {
    let script = fake_ytdlp();
    app_with_env(&[
        ("YTDLP_ENABLED", "true"),
        ("YTDLP_BINARY", script.to_string_lossy().as_ref()),
    ])
}

#[laravel::test(app = app_with_ytdlp)]
async fn youtube_download_should_use_ytdlp_when_enabled(app: Application) -> laravel::Result<()> {
    let key = setup_admin(&app).await;
    let episode_id = create_youtube_episode().await?;

    let response = app
        .post(format!("/api/v1/episodes/{episode_id}/download"))
        .header("X-API-Key", &key)
        .await;
    response.assert_status(201);
    assert_eq!(response.json()["mime_type"], json!("audio/mpeg"));

    let media = app
        .get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .await;
    media.assert_ok();
    assert_eq!(media.text(), "YTDLP-AUDIO");
    Ok(())
}

#[laravel::test(app = app_with_temp)]
async fn youtube_download_should_be_rejected_when_ytdlp_is_disabled(app: Application) -> laravel::Result<()> {
    let key = setup_admin(&app).await;
    let episode_id = create_youtube_episode().await?;
    let response = app
        .post(format!("/api/v1/episodes/{episode_id}/download"))
        .header("X-API-Key", &key)
        .await;
    response.assert_status(400);
    assert_eq!(response.json()["error_code"], json!("YTDLP_DISABLED"));
    Ok(())
}

fn app_with_temp() -> Application {
    app_with_env(&[])
}

fn fake_ytdlp_backfill() -> PathBuf {
    let script = std::env::temp_dir().join(format!("mion-fake-ytdlp-backfill-{}.sh", std::process::id()));
    let content = "#!/bin/sh\nprintf '%s' '{\"entries\":[{\"id\":\"dQw4w9WgXcQ\",\"title\":\"Backfilled One\",\"duration\":120,\"timestamp\":1704067200},{\"id\":\"abcdefghijk\",\"title\":\"Backfilled Two\",\"duration\":90,\"upload_date\":\"20240102\"}]}'\n";
    std::fs::write(&script, content).expect("write fake yt-dlp backfill");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod fake yt-dlp backfill");
    }
    script
}

#[laravel::test(app = app_with_temp)]
async fn single_youtube_video_url_should_subscribe_as_a_one_episode_podcast(app: Application) -> laravel::Result<()> {
    let key = setup_admin(&app).await;
    let created = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": "https://www.youtube.com/watch?v=dQw4w9WgXcQ" }))
        .await;
    created.assert_status(201);
    let podcast_id = created.json()["id"].as_u64().expect("podcast id");
    assert_eq!(created.json()["youtube_single_video_id"].as_str(), Some("dQw4w9WgXcQ"));

    let episodes = app
        .get(format!("/api/v1/episodes?podcast_id={podcast_id}"))
        .header("X-API-Key", &key)
        .await;
    episodes.assert_ok();
    assert_eq!(episodes.json().as_array().map(Vec::len), Some(1));
    assert_eq!(episodes.json()[0]["media_type"].as_str(), Some("video/youtube"));

    let detail = app
        .get(format!("/api/v1/podcasts/{podcast_id}"))
        .header("X-API-Key", &key)
        .await;
    detail.assert_ok();
    assert_eq!(detail.json()["refreshing"], json!(false));
    Ok(())
}

fn app_with_ytdlp_backfill() -> Application {
    let script = fake_ytdlp_backfill();
    app_with_env(&[
        ("YTDLP_ENABLED", "true"),
        ("YTDLP_BINARY", script.to_string_lossy().as_ref()),
    ])
}

#[laravel::test(app = app_with_ytdlp_backfill)]
async fn youtube_backfill_should_add_older_videos_and_skip_duplicates(app: Application) -> laravel::Result<()> {
    let key = setup_admin(&app).await;
    let podcast = create!(Podcast {
        rss_url: "https://www.youtube.com/feeds/videos.xml?channel_id=UC1234567890abcdefghijkl",
        title: "Backfill Show",
        is_shared: true,
    })
    .await?;

    let first = app
        .post(format!("/api/v1/podcasts/{}/youtube/backfill?limit=2", podcast.id))
        .header("X-API-Key", &key)
        .await;
    first.assert_ok();
    assert_eq!(first.json()["fetched"], json!(2));
    assert_eq!(first.json()["added"], json!(2));

    let episodes = app
        .get(format!("/api/v1/episodes?podcast_id={}", podcast.id))
        .header("X-API-Key", &key)
        .await;
    episodes.assert_ok();
    let list = episodes.json();
    assert_eq!(list.as_array().map(Vec::len), Some(2));
    assert!(
        list.as_array()
            .unwrap()
            .iter()
            .any(|ep| ep["title"] == "Backfilled One")
    );
    assert!(list.as_array().unwrap().iter().any(|ep| ep["duration_seconds"] == 90));

    let second = app
        .post(format!("/api/v1/podcasts/{}/youtube/backfill?limit=2", podcast.id))
        .header("X-API-Key", &key)
        .await;
    second.assert_ok();
    assert_eq!(second.json()["added"], json!(0));
    Ok(())
}

use std::sync::{Arc, Mutex};

use app::models::{DownloadEvent, EpisodeFile, EpisodeSkipSegment};
use laravel::time::Timestamp;

fn fake_ytdlp_requiring_marker() -> PathBuf {
    let script = std::env::temp_dir().join(format!("mion-fake-ytdlp-marker-{}.sh", std::process::id()));
    let content = "#!/bin/sh\nfound=\"\"\nout=\"\"\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = \"--extra-marker\" ]; then found=1; fi\n  if [ \"$1\" = \"-o\" ]; then shift; out=\"$1\"; fi\n  shift\ndone\nif [ -z \"$found\" ]; then echo 'missing extra marker' >&2; exit 1; fi\nfile=$(printf '%s' \"$out\" | sed 's/%(ext)s/mp3/')\nprintf 'YTDLP-MARKED' > \"$file\"\n";
    std::fs::write(&script, content).expect("write marker yt-dlp");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod marker yt-dlp");
    }
    script
}

fn app_with_ytdlp_marker() -> Application {
    let script = fake_ytdlp_requiring_marker();
    app_with_env(&[
        ("YTDLP_ENABLED", "true"),
        ("YTDLP_BINARY", script.to_string_lossy().as_ref()),
        ("YTDLP_EXTRA_ARGS", "--no-warnings --extra-marker"),
    ])
}

#[laravel::test(app = app_with_ytdlp_marker)]
async fn youtube_download_should_pass_custom_ytdlp_extra_args(app: Application) -> laravel::Result<()> {
    let key = setup_admin(&app).await;
    let episode_id = create_youtube_episode().await?;
    let response = app
        .post(format!("/api/v1/episodes/{episode_id}/download"))
        .header("X-API-Key", &key)
        .await;
    response.assert_status(201);
    let media = app
        .get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .await;
    media.assert_ok();
    assert_eq!(media.text(), "YTDLP-MARKED");
    Ok(())
}

fn fake_ytdlp_refresh() -> PathBuf {
    let script = std::env::temp_dir().join(format!("mion-fake-ytdlp-refresh-{}.sh", std::process::id()));
    let content = "#!/bin/sh\nout=\"\"\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = \"-o\" ]; then shift; out=\"$1\"; fi\n  shift\ndone\nfile=$(printf '%s' \"$out\" | sed 's/%(ext)s/mp3/')\nprintf 'YTDLP-REFRESHED' > \"$file\"\n";
    std::fs::write(&script, content).expect("write refresh yt-dlp");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod refresh yt-dlp");
    }
    script
}

fn app_with_ytdlp_refresh() -> Application {
    let script = fake_ytdlp_refresh();
    app_with_env(&[
        ("YTDLP_ENABLED", "true"),
        ("YTDLP_BINARY", script.to_string_lossy().as_ref()),
        ("YTDLP_REDOWNLOAD_DAYS", "1"),
        ("SPONSORBLOCK_ENABLED", "false"),
    ])
}

fn spawn_sponsorblock_segments_server() -> String {
    use std::sync::OnceLock;
    static URL: OnceLock<String> = OnceLock::new();
    URL.get_or_init(|| {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind sponsorblock");
        let addr = listener.local_addr().expect("addr");
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut buf = [0u8; 4096];
                let n = std::io::Read::read(&mut stream, &mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]);
                let body = if request.starts_with("GET /api/skipSegments?") {
                    r#"[{"UUID":"fresh","category":"sponsor","segment":[5.0,12.0],"actionType":"skip","description":"Fresh Sponsor"}]"#
                } else {
                    "[]"
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = std::io::Write::write_all(&mut stream, response.as_bytes());
            }
        });
        format!("http://{addr}")
    })
    .clone()
}

fn app_with_ytdlp_refresh_and_sponsorblock() -> Application {
    let script = fake_ytdlp_refresh();
    let api_url = spawn_sponsorblock_segments_server();
    app_with_env(&[
        ("YTDLP_ENABLED", "true"),
        ("YTDLP_BINARY", script.to_string_lossy().as_ref()),
        ("YTDLP_REDOWNLOAD_DAYS", "1"),
        ("SPONSORBLOCK_ENABLED", "true"),
        ("SPONSORBLOCK_API_URL", &api_url),
        ("SPONSORBLOCK_CATEGORIES", "sponsor"),
    ])
}

#[laravel::test(app = app_with_ytdlp_refresh)]
async fn maintenance_should_redownload_stale_youtube_media(app: Application) -> laravel::Result<()> {
    let key = setup_admin(&app).await;
    let podcast = create!(Podcast {
        rss_url: "https://www.youtube.com/feeds/videos.xml?channel_id=UC1234567890abcdefghijkl",
        title: "Refresh Show",
        is_shared: true,
    })
    .await?;
    let episode = create!(Episode {
        podcast_id: podcast.id,
        guid: "yt:video:dQw4w9WgXcQ",
        title: "Stale Video",
        audio_url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        media_type: Some("video/youtube"),
    })
    .await?;
    let old = Timestamp::from_second(100).expect("timestamp");
    create!(EpisodeFile {
        episode_id: episode.id,
        local_path: format!("podcasts/{}/old.mp3", podcast.id),
        file_size_bytes: 5,
        mime_type: Some("audio/mpeg"),
        downloaded_at: old,
    })
    .await?;

    let run = app.post("/api/v1/maintenance/run").header("X-API-Key", &key).await;
    run.assert_ok();
    assert_eq!(run.json()["redownloaded"], json!(1));

    let media = app
        .get(format!("/media/episodes/{}", episode.id))
        .header("X-API-Key", &key)
        .await;
    media.assert_ok();
    assert_eq!(media.text(), "YTDLP-REFRESHED");
    Ok(())
}

fn fake_ytdlp_failing() -> PathBuf {
    let script = std::env::temp_dir().join(format!("mion-fake-ytdlp-fail-{}.sh", std::process::id()));
    std::fs::write(&script, "#!/bin/sh\necho 'simulated yt-dlp failure' >&2\nexit 1\n").expect("write failing yt-dlp");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod failing yt-dlp");
    }
    script
}

async fn spawn_webhook_recorder() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind webhook");
    let addr = listener.local_addr().expect("addr");
    let bodies: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let recorded = bodies.clone();
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let recorded = recorded.clone();
            tokio::spawn(async move {
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                let mut header_end = None;
                while header_end.is_none() {
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    raw.extend_from_slice(&buf[..n]);
                    header_end = raw.windows(4).position(|window| window == b"\r\n\r\n");
                }
                let end = header_end.unwrap();
                let headers = String::from_utf8_lossy(&raw[..end]).to_string();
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
                recorded.lock().unwrap().push(body);
                let _ = socket
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
                    .await;
            });
        }
    });
    (format!("http://{addr}/hook"), bodies)
}

fn app_with_ytdlp_failing_and_retry() -> Application {
    let script = fake_ytdlp_failing();
    app_with_env(&[
        ("YTDLP_ENABLED", "true"),
        ("YTDLP_BINARY", script.to_string_lossy().as_ref()),
        ("YTDLP_RETRY_MAX", "1"),
    ])
}

#[laravel::test(app = app_with_ytdlp_failing_and_retry)]
async fn maintenance_should_retry_failed_ytdlp_downloads_and_send_digest(app: Application) -> laravel::Result<()> {
    let key = setup_admin(&app).await;
    let (webhook_url, bodies) = spawn_webhook_recorder().await;
    let configured = app
        .patch("/api/v1/settings/server")
        .header("X-API-Key", &key)
        .json(json!({
            "webhook_enabled": true,
            "webhook_url": webhook_url,
            "webhook_events": ["download_failed"]
        }))
        .await;
    configured.assert_ok();

    let episode_id = create_youtube_episode().await?;
    let episode = Episode::find(episode_id).await?.expect("episode");
    create!(DownloadEvent {
        episode_id: episode.id,
        podcast_id: episode.podcast_id,
        user_id: None::<u64>,
        client: "web",
        feed_key: None::<&str>,
        status: "failed",
        bytes: 0,
        error_message: Some("initial failure"),
    })
    .await?;

    let run = app.post("/api/v1/maintenance/run").header("X-API-Key", &key).await;
    run.assert_ok();
    assert_eq!(run.json()["digest_notifications"], json!(1));
    let recorded = bodies.lock().unwrap().clone();
    assert_eq!(recorded.len(), 1, "expected one digest webhook");
    assert!(recorded[0].contains("failure digest"));
    assert!(recorded[0].contains("retry 1/1"));
    Ok(())
}

#[laravel::test(app = app_with_ytdlp_failing_and_retry)]
async fn maintenance_should_stop_retrying_after_retry_limit(app: Application) -> laravel::Result<()> {
    let key = setup_admin(&app).await;
    let episode_id = create_youtube_episode().await?;
    let episode = Episode::find(episode_id).await?.expect("episode");
    create!(DownloadEvent {
        episode_id: episode.id,
        podcast_id: episode.podcast_id,
        user_id: None::<u64>,
        client: "web",
        feed_key: None::<&str>,
        status: "failed",
        bytes: 0,
        error_message: Some("initial failure"),
    })
    .await?;

    for expected_digest in [1, 0, 0] {
        let run = app.post("/api/v1/maintenance/run").header("X-API-Key", &key).await;
        run.assert_ok();
        assert_eq!(run.json()["digest_notifications"], json!(expected_digest));
    }
    let retry_events: Vec<DownloadEvent> = DownloadEvent::query()
        .filter(DownloadEvent::episode_id.eq(episode_id) & DownloadEvent::client.eq("ytdlp-retry"))
        .get()
        .await?;
    assert_eq!(
        retry_events.len(),
        1,
        "only one retry should be attempted at retry max 1"
    );
    Ok(())
}

fn fake_ytdlp_fail_then_succeed() -> PathBuf {
    let script = std::env::temp_dir().join(format!("mion-fake-ytdlp-flaky-{}.sh", std::process::id()));
    let counter = std::env::temp_dir().join(format!("mion-fake-ytdlp-flaky-{}.count", std::process::id()));
    let _ = std::fs::remove_file(&counter);
    let content = format!(
        "#!/bin/sh\ncount_file='{}'\ncount=0\nif [ -f \"$count_file\" ]; then count=$(cat \"$count_file\"); fi\ncount=$((count + 1))\nprintf '%s' \"$count\" > \"$count_file\"\nif [ \"$count\" -lt 2 ]; then echo 'transient failure' >&2; exit 1; fi\nout=\"\"\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = \"-o\" ]; then shift; out=\"$1\"; fi\n  shift\ndone\nfile=$(printf '%s' \"$out\" | sed 's/%(ext)s/mp3/')\nprintf 'YTDLP-RECOVERED' > \"$file\"\n",
        counter.display()
    );
    std::fs::write(&script, content).expect("write flaky yt-dlp");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod flaky yt-dlp");
    }
    script
}

fn app_with_flaky_ytdlp() -> Application {
    let script = fake_ytdlp_fail_then_succeed();
    app_with_env(&[
        ("YTDLP_ENABLED", "true"),
        ("YTDLP_BINARY", script.to_string_lossy().as_ref()),
        ("YTDLP_RETRY_MAX", "2"),
    ])
}

#[laravel::test(app = app_with_flaky_ytdlp)]
async fn maintenance_should_recover_after_retry_success_without_digest(app: Application) -> laravel::Result<()> {
    let key = setup_admin(&app).await;
    let episode_id = create_youtube_episode().await?;
    let episode = Episode::find(episode_id).await?.expect("episode");
    create!(DownloadEvent {
        episode_id: episode.id,
        podcast_id: episode.podcast_id,
        user_id: None::<u64>,
        client: "web",
        feed_key: None::<&str>,
        status: "failed",
        bytes: 0,
        error_message: Some("initial failure"),
    })
    .await?;

    let first = app.post("/api/v1/maintenance/run").header("X-API-Key", &key).await;
    first.assert_ok();
    assert_eq!(first.json()["digest_notifications"], json!(1));

    let second = app.post("/api/v1/maintenance/run").header("X-API-Key", &key).await;
    second.assert_ok();
    assert_eq!(second.json()["retried_downloads"], json!(1));
    assert_eq!(second.json()["digest_notifications"], json!(0));

    let media = app
        .get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .await;
    media.assert_ok();
    assert_eq!(media.text(), "YTDLP-RECOVERED");
    Ok(())
}

#[laravel::test(app = app_with_ytdlp_failing_and_retry)]
async fn maintenance_should_aggregate_multiple_ytdlp_failures_into_one_digest(app: Application) -> laravel::Result<()> {
    let key = setup_admin(&app).await;
    let (webhook_url, bodies) = spawn_webhook_recorder().await;
    let configured = app
        .patch("/api/v1/settings/server")
        .header("X-API-Key", &key)
        .json(json!({
            "webhook_enabled": true,
            "webhook_url": webhook_url,
            "webhook_events": ["download_failed"]
        }))
        .await;
    configured.assert_ok();

    let podcast = create!(Podcast {
        rss_url: "https://www.youtube.com/feeds/videos.xml?channel_id=UC1234567890abcdefghijkl",
        title: "Digest Show",
        is_shared: true,
    })
    .await?;
    for (index, guid) in ["yt:video:dQw4w9WgXcQ", "yt:video:aaaaaaaaaaa"].iter().enumerate() {
        let episode = create!(Episode {
            podcast_id: podcast.id,
            guid: *guid,
            title: format!("Failed Episode {}", index + 1),
            audio_url: format!("https://www.youtube.com/watch?v={guid}"),
            media_type: Some("video/youtube"),
        })
        .await?;
        create!(DownloadEvent {
            episode_id: episode.id,
            podcast_id: podcast.id,
            user_id: None::<u64>,
            client: "web",
            feed_key: None::<&str>,
            status: "failed",
            bytes: 0,
            error_message: Some("initial failure"),
        })
        .await?;
    }

    let run = app.post("/api/v1/maintenance/run").header("X-API-Key", &key).await;
    run.assert_ok();
    assert_eq!(run.json()["digest_notifications"], json!(1));
    let recorded = bodies.lock().unwrap().clone();
    assert_eq!(recorded.len(), 1, "two failures should produce one digest webhook");
    assert!(recorded[0].contains("Failed Episode 1"));
    assert!(recorded[0].contains("Failed Episode 2"));
    assert!(recorded[0].contains("digest (2)"));
    Ok(())
}

#[laravel::test(app = app_with_ytdlp_failing_and_retry)]
async fn maintenance_should_ignore_failed_events_older_than_retry_window(app: Application) -> laravel::Result<()> {
    let key = setup_admin(&app).await;
    let episode_id = create_youtube_episode().await?;
    let episode = Episode::find(episode_id).await?.expect("episode");
    let old = Timestamp::from_second(100).expect("timestamp");
    create!(DownloadEvent {
        episode_id: episode.id,
        podcast_id: episode.podcast_id,
        user_id: None::<u64>,
        client: "web",
        feed_key: None::<&str>,
        status: "failed",
        bytes: 0,
        error_message: Some("old failure"),
        created_at: old,
    })
    .await?;

    let run = app.post("/api/v1/maintenance/run").header("X-API-Key", &key).await;
    run.assert_ok();
    assert_eq!(run.json()["digest_notifications"], json!(0));
    let retry_events: Vec<DownloadEvent> = DownloadEvent::query()
        .filter(DownloadEvent::episode_id.eq(episode_id) & DownloadEvent::client.eq("ytdlp-retry"))
        .get()
        .await?;
    assert!(retry_events.is_empty());
    Ok(())
}

#[laravel::test(app = app_with_ytdlp_refresh_and_sponsorblock)]
async fn maintenance_should_refresh_sponsorblock_segments_for_stale_youtube_media(
    app: Application,
) -> laravel::Result<()> {
    let key = setup_admin(&app).await;
    let podcast = create!(Podcast {
        rss_url: "https://www.youtube.com/feeds/videos.xml?channel_id=UC1234567890abcdefghijkl",
        title: "Sponsor Refresh Show",
        is_shared: true,
    })
    .await?;
    let episode = create!(Episode {
        podcast_id: podcast.id,
        guid: "yt:video:dQw4w9WgXcQ",
        title: "Stale Sponsor Video",
        audio_url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        media_type: Some("video/youtube"),
    })
    .await?;
    let old = Timestamp::from_second(100).expect("timestamp");
    create!(EpisodeFile {
        episode_id: episode.id,
        local_path: format!("podcasts/{}/old.mp3", podcast.id),
        file_size_bytes: 5,
        mime_type: Some("audio/mpeg"),
        downloaded_at: old,
    })
    .await?;
    create!(EpisodeSkipSegment {
        episode_id: episode.id,
        start_time: 1.0,
        end_time: 2.0,
        category: "ad",
        title: "Old Segment",
        source: "sponsorblock",
        confidence: Some(0.8),
    })
    .await?;

    let run = app.post("/api/v1/maintenance/run").header("X-API-Key", &key).await;
    run.assert_ok();
    assert_eq!(run.json()["redownloaded"], json!(1));
    assert_eq!(run.json()["sponsorblock_updated"], json!(1));

    let stored: Vec<EpisodeSkipSegment> = EpisodeSkipSegment::query()
        .filter(EpisodeSkipSegment::episode_id.eq(episode.id) & EpisodeSkipSegment::source.eq("sponsorblock"))
        .get()
        .await?;
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].title, "Fresh Sponsor");
    assert!((stored[0].start_time - 5.0).abs() < 1e-6);
    Ok(())
}

fn fake_ytdlp_slow_failing() -> PathBuf {
    let script = std::env::temp_dir().join(format!("mion-fake-ytdlp-slow-{}.sh", std::process::id()));
    std::fs::write(&script, "#!/bin/sh\nsleep 0.2\necho 'slow failure' >&2\nexit 1\n")
        .expect("write slow failing yt-dlp");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod slow yt-dlp");
    }
    script
}

fn app_with_slow_failing_ytdlp() -> Application {
    let script = fake_ytdlp_slow_failing();
    app_with_env(&[
        ("YTDLP_ENABLED", "true"),
        ("YTDLP_BINARY", script.to_string_lossy().as_ref()),
        ("YTDLP_RETRY_MAX", "1"),
    ])
}

#[laravel::test(app = app_with_slow_failing_ytdlp)]
async fn concurrent_maintenance_runs_should_be_serialized(app: Application) -> laravel::Result<()> {
    let key = setup_admin(&app).await;
    let episode_id = create_youtube_episode().await?;
    let episode = Episode::find(episode_id).await?.expect("episode");
    create!(DownloadEvent {
        episode_id: episode.id,
        podcast_id: episode.podcast_id,
        user_id: None::<u64>,
        client: "web",
        feed_key: None::<&str>,
        status: "failed",
        bytes: 0,
        error_message: Some("initial failure"),
    })
    .await?;

    let first = app.post("/api/v1/maintenance/run").header("X-API-Key", &key);
    let second = app.post("/api/v1/maintenance/run").header("X-API-Key", &key);
    let (a, b) = tokio::join!(first, second);
    a.assert_ok();
    b.assert_ok();
    let digests = a.json()["digest_notifications"].as_u64().unwrap_or_default()
        + b.json()["digest_notifications"].as_u64().unwrap_or_default();
    assert_eq!(digests, 1, "overlapping runs must not duplicate retries/digests");
    let retry_events: Vec<DownloadEvent> = DownloadEvent::query()
        .filter(DownloadEvent::episode_id.eq(episode_id) & DownloadEvent::client.eq("ytdlp-retry"))
        .get()
        .await?;
    assert_eq!(retry_events.len(), 1);
    Ok(())
}
