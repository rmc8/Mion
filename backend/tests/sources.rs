use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use laravel::testing::prelude::*;

fn app_with_env(envs: &[(&str, &str)]) -> Application {
    static NEXT_TEST: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_TEST.fetch_add(1, Ordering::SeqCst);
    let base: PathBuf = std::env::temp_dir().join(format!("mion-sources-test-{}-{id}", std::process::id()));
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
    let script = std::env::temp_dir().join(format!("mion-fake-ytdlp-sources-{}.sh", std::process::id()));
    let content = r#"#!/bin/sh
flat=0
for arg in "$@"; do
  if [ "$arg" = "--flat-playlist" ]; then flat=1; fi
done
if [ "$flat" = "1" ]; then
  case "$*" in
    *twitch.tv*)
      printf '%s' '{"entries":[{"id":"2200001","title":"Twitch VOD","duration":600,"timestamp":1700000000,"webpage_url":"https://www.twitch.tv/videos/2200001"},{"id":"2200002","title":"Live Now","is_live":true,"webpage_url":"https://www.twitch.tv/videos/2200002"}]}'
      ;;
    *dailymotion.com*)
      printf '%s' '{"entries":[{"id":"xabc123","title":"Dailymotion VOD","duration":120,"upload_date":"20240102","url":"https://www.dailymotion.com/video/xabc123"}]}'
      ;;
    *)
      printf '%s' '{"entries":[]}'
      ;;
  esac
  exit 0
fi
out=""
while [ $# -gt 0 ]; do
  if [ "$1" = "-o" ]; then shift; out="$1"; fi
  shift
done
file=$(printf '%s' "$out" | sed 's/%(ext)s/mp3/')
printf 'YTDLP-AUDIO' > "$file"
"#;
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

fn app_with_sources_enabled() -> Application {
    let script = fake_ytdlp();
    app_with_env(&[
        ("YTDLP_ENABLED", "true"),
        ("YTDLP_BINARY", script.to_string_lossy().as_ref()),
    ])
}

fn app_with_sources_disabled() -> Application {
    let script = fake_ytdlp();
    app_with_env(&[
        ("YTDLP_ENABLED", "false"),
        ("YTDLP_BINARY", script.to_string_lossy().as_ref()),
    ])
}

#[laravel::test(app = app_with_sources_disabled)]
async fn twitch_and_dailymotion_subscriptions_require_ytdlp(app: Application) {
    let key = setup_admin(&app).await;
    let response = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": "https://www.twitch.tv/some_channel" }))
        .await;
    response.assert_status(400);
    assert_eq!(response.json()["error_code"], json!("YTDLP_DISABLED"));
}

#[laravel::test(app = app_with_sources_enabled)]
async fn twitch_and_dailymotion_channels_subscribe_refresh_and_download(app: Application) {
    let key = setup_admin(&app).await;

    let twitch = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": "https://www.twitch.tv/some_channel" }))
        .await;
    twitch.assert_status(201);
    let twitch_json = twitch.json();
    assert_eq!(twitch_json["title"].as_str(), Some("Twitch · some_channel"));
    assert_eq!(
        twitch_json["rss_url"].as_str(),
        Some("https://www.twitch.tv/some_channel/videos")
    );
    let twitch_id = twitch_json["id"].as_u64().expect("twitch podcast id");

    let twitch_episodes = app
        .get(format!("/api/v1/episodes?podcast_id={twitch_id}"))
        .header("X-API-Key", &key)
        .await;
    twitch_episodes.assert_ok();
    let episodes = twitch_episodes.json();
    let list = episodes.as_array().expect("episode list");
    assert_eq!(list.len(), 1, "live broadcasts are skipped: {list:?}");
    assert_eq!(list[0]["title"].as_str(), Some("Twitch VOD"));
    assert_eq!(list[0]["media_type"].as_str(), Some("video/ytdlp"));
    assert_eq!(
        list[0]["audio_url"].as_str(),
        Some("https://www.twitch.tv/videos/2200001")
    );
    assert_eq!(list[0]["duration_seconds"].as_i64(), Some(600));
    let episode_id = list[0]["id"].as_u64().expect("episode id");

    // Refreshing re-lists the channel through yt-dlp without duplicating episodes.
    let refreshed = app
        .post(format!("/api/v1/podcasts/{twitch_id}/refresh"))
        .header("X-API-Key", &key)
        .await;
    refreshed.assert_ok();
    assert_eq!(refreshed.json()["status"], json!("updated"));
    assert_eq!(refreshed.json()["added_episodes"].as_u64(), Some(0));

    // Streaming a yt-dlp episode before download must fail explicitly instead of proxying the page.
    let stream = app
        .get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .await;
    stream.assert_status(409);
    assert_eq!(stream.json()["error_code"], json!("YTDLP_MEDIA_REQUIRES_DOWNLOAD"));

    // yt-dlp-backed episodes download through yt-dlp.
    let download = app
        .post(format!("/api/v1/episodes/{episode_id}/download"))
        .header("X-API-Key", &key)
        .await;
    download.assert_status(201);
    assert_eq!(download.json()["mime_type"], json!("audio/mpeg"));
    // Once downloaded, the stored file is served from the local media endpoint.
    app.get(format!("/media/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .await
        .assert_ok();

    let dailymotion = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": "https://www.dailymotion.com/some-channel" }))
        .await;
    dailymotion.assert_status(201);
    let dm_json = dailymotion.json();
    assert_eq!(dm_json["title"].as_str(), Some("Dailymotion · some-channel"));
    let dm_id = dm_json["id"].as_u64().expect("dailymotion podcast id");
    let dm_episodes = app
        .get(format!("/api/v1/episodes?podcast_id={dm_id}"))
        .header("X-API-Key", &key)
        .await;
    let dm_list = dm_episodes.json();
    assert_eq!(
        dm_list[0]["audio_url"].as_str(),
        Some("https://www.dailymotion.com/video/xabc123")
    );
    assert_eq!(dm_list[0]["guid"].as_str(), Some("ytdlp:xabc123"));

    // gPodder subscription uploads also resolve Twitch channels.
    let gpodder = app
        .post("/api/2/subscriptions/admin@example.com/phone.json")
        .header("X-API-Key", &key)
        .json(json!({ "add": ["https://www.twitch.tv/other_channel"], "remove": [] }))
        .await;
    gpodder.assert_ok();
    let podcasts = app.get("/api/v1/podcasts").header("X-API-Key", &key).await;
    assert!(
        podcasts
            .json()
            .as_array()
            .expect("podcasts")
            .iter()
            .any(|podcast| podcast["rss_url"].as_str() == Some("https://www.twitch.tv/other_channel/videos")),
        "{podcasts:?}"
    );
}
