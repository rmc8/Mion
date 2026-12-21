use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use app::models::{ApiKey, User};
use app::support::auth::{API_KEY_PREFIX, generate_token};
use laravel::model::create;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn app_with_private_urls() -> Application {
    static NEXT_TEST: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_TEST.fetch_add(1, Ordering::SeqCst);
    let data_dir = std::env::temp_dir().join(format!("mion-transcript-test-{}-{id}", std::process::id()));
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("DATA_DIR", data_dir.to_string_lossy().to_string())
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

async fn create_regular_user_key() -> String {
    let user = User::factory().create().await.expect("factory user should be created");
    let token = generate_token(API_KEY_PREFIX);
    create!(ApiKey {
        user_id: user.id,
        name: "Regular Phone",
        key_prefix: &token.prefix,
        key_hash: &token.hash,
    })
    .await
    .expect("regular user api key should be created");
    token.plaintext
}

struct Fixture {
    base_url: String,
    transcript_hits: Arc<AtomicUsize>,
    transcribe_hits: Arc<AtomicUsize>,
}

async fn spawn_fixture_server() -> Fixture {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback listener should bind");
    let addr = listener.local_addr().expect("listener should have local addr");
    let transcript_hits = Arc::new(AtomicUsize::new(0));
    let transcript_hits_clone = Arc::clone(&transcript_hits);
    let transcribe_hits = Arc::new(AtomicUsize::new(0));
    let transcribe_hits_clone = Arc::clone(&transcribe_hits);

    let feed = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:podcast="https://podcastindex.org/namespace/1.0">
  <channel>
    <title>Transcript Radio</title>
    <description>Podcast with transcripts</description>
    <item>
      <guid>ep-transcript-1</guid>
      <title>Episode With Transcript</title>
      <enclosure url="http://{addr}/audio.mp3" length="32" type="audio/mpeg" />
      <podcast:transcript url="http://{addr}/transcript.vtt" type="text/vtt" language="ja" />
    </item>
  </channel>
</rss>"#
    );
    let feed = Arc::new(feed);

    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let feed = Arc::clone(&feed);
            let transcript_hits = Arc::clone(&transcript_hits_clone);
            let transcribe_hits = Arc::clone(&transcribe_hits_clone);
            tokio::spawn(async move {
                let mut buf = [0u8; 8192];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .unwrap_or("")
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/");

                let (status, content_type, body) = match path {
                    "/feed.xml" => ("200 OK", "application/rss+xml", feed.as_str().to_string()),
                    "/transcript.vtt" => {
                        transcript_hits.fetch_add(1, Ordering::SeqCst);
                        (
                            "200 OK",
                            "text/vtt",
                            "WEBVTT\n\n00:00:01.000 --> 00:00:03.000\nこんにちは世界\n\n00:00:05.000 --> 00:00:07.000\n全文検索のテスト\n".to_string(),
                        )
                    }
                    "/audio.mp3" => ("200 OK", "audio/mpeg", "ID3fakeaudio-content-0123456789".to_string()),
                    "/v1/audio/transcriptions" => {
                        transcribe_hits.fetch_add(1, Ordering::SeqCst);
                        (
                            "200 OK",
                            "application/json",
                            r#"{"text":"Whisper transcription sample","segments":[{"start":0.0,"end":2.0,"text":"Whisper transcription sample"}]}"#.to_string(),
                        )
                    }
                    _ => ("404 Not Found", "text/plain", "not found".to_string()),
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    });

    Fixture {
        base_url: format!("http://{addr}"),
        transcript_hits,
        transcribe_hits,
    }
}

#[laravel::test(app = app_with_private_urls)]
async fn podcast_transcript_should_be_fetched_cached_and_searchable(app: Application) {
    let fixture = spawn_fixture_server().await;
    let key = setup_admin(&app).await;

    let created = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": format!("{}/feed.xml", fixture.base_url) }))
        .await;
    created.assert_status(201);
    let podcast_id = created.json()["id"].as_u64().expect("podcast id");

    let episodes = app
        .get(format!("/api/v1/episodes?podcast_id={podcast_id}"))
        .header("X-API-Key", &key)
        .await;
    episodes.assert_ok();
    let episode = &episodes.json()[0];
    let episode_id = episode["id"].as_u64().expect("episode id");
    let expected_transcript_url = format!("{}/transcript.vtt", fixture.base_url);
    assert_eq!(
        episode["transcript_url"].as_str(),
        Some(expected_transcript_url.as_str())
    );

    let shown = app
        .get(format!("/api/v1/episodes/{episode_id}"))
        .header("X-API-Key", &key)
        .await;
    shown.assert_ok();
    assert_eq!(shown.json()["transcript_type"].as_str(), Some("text/vtt"));
    assert_eq!(shown.json()["transcript_language"].as_str(), Some("ja"));

    let first = app
        .get(format!("/api/v1/episodes/{episode_id}/transcript"))
        .header("X-API-Key", &key)
        .await;
    first.assert_ok();
    let transcript = &first.json()["transcript"];
    assert_eq!(transcript["source"].as_str(), Some("podcast_transcript"));
    assert_eq!(transcript["segments"].as_array().map(Vec::len), Some(2));
    assert!(
        transcript["content"]
            .as_str()
            .is_some_and(|text| text.contains("全文検索のテスト"))
    );
    assert_eq!(fixture.transcript_hits.load(Ordering::SeqCst), 1);

    // A second read uses the stored row instead of fetching again.
    app.get(format!("/api/v1/episodes/{episode_id}/transcript"))
        .header("X-API-Key", &key)
        .await
        .assert_ok();
    assert_eq!(fixture.transcript_hits.load(Ordering::SeqCst), 1);

    let search = app
        .get("/api/v1/transcripts/search?q=検索")
        .header("X-API-Key", &key)
        .await;
    search.assert_ok();
    assert_eq!(search.header("x-total-count"), Some("1"));
    let results = search.json();
    let results = results.as_array().expect("search results array");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["episode_id"].as_u64(), Some(episode_id));
    assert_eq!(results[0]["podcast_id"].as_u64(), Some(podcast_id));
    assert_eq!(results[0]["podcast_title"].as_str(), Some("Transcript Radio"));
    assert_eq!(results[0]["episode_title"].as_str(), Some("Episode With Transcript"));
    assert!((results[0]["start_time"].as_f64().unwrap_or_default() - 5.0).abs() < 1e-6);
    assert!(results[0]["snippet"].as_str().is_some_and(|text| text.contains("検索")));

    // A three-plus character query goes through the SQLite FTS5 trigram index.
    let fts_search = app
        .get("/api/v1/transcripts/search?q=全文検索")
        .header("X-API-Key", &key)
        .await;
    fts_search.assert_ok();
    assert_eq!(fts_search.header("x-total-count"), Some("1"));
    assert_eq!(fts_search.json()[0]["episode_id"].as_u64(), Some(episode_id));

    // A non-subscribed user cannot see the episode transcript or search it.
    let regular_key = create_regular_user_key().await;
    app.get(format!("/api/v1/episodes/{episode_id}/transcript"))
        .header("X-API-Key", &regular_key)
        .await
        .assert_status(404);
    let regular_search = app
        .get("/api/v1/transcripts/search?q=検索")
        .header("X-API-Key", &regular_key)
        .await;
    regular_search.assert_ok();
    assert_eq!(regular_search.header("x-total-count"), Some("0"));
    assert_eq!(regular_search.json().as_array().map(Vec::len), Some(0));

    // Replacing the stored transcript keeps the FTS index in sync via the update trigger.
    app.patch("/api/v1/settings/server")
        .header("X-API-Key", &key)
        .json(json!({
            "transcription_provider": "openai",
            "transcription_api_key": "sk-secret-test-key",
            "transcription_base_url": format!("{}/v1", fixture.base_url),
            "transcription_model": "whisper-1",
            "transcription_language": "ja"
        }))
        .await
        .assert_ok();
    app.post(format!("/api/v1/episodes/{episode_id}/transcribe"))
        .header("X-API-Key", &key)
        .await
        .assert_ok();
    let updated_search = app
        .get("/api/v1/transcripts/search?q=Whisper")
        .header("X-API-Key", &key)
        .await;
    updated_search.assert_ok();
    assert_eq!(updated_search.header("x-total-count"), Some("1"));
    let stale_search = app
        .get("/api/v1/transcripts/search?q=全文検索")
        .header("X-API-Key", &key)
        .await;
    stale_search.assert_ok();
    assert_eq!(stale_search.header("x-total-count"), Some("0"));
}

#[laravel::test(app = app_with_private_urls)]
async fn transcription_should_call_openai_compatible_provider_and_hide_api_key(app: Application) {
    let fixture = spawn_fixture_server().await;
    let key = setup_admin(&app).await;

    let created = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": format!("{}/feed.xml", fixture.base_url) }))
        .await;
    created.assert_status(201);
    let podcast_id = created.json()["id"].as_u64().expect("podcast id");
    let episodes = app
        .get(format!("/api/v1/episodes?podcast_id={podcast_id}"))
        .header("X-API-Key", &key)
        .await;
    let episode_id = episodes.json()[0]["id"].as_u64().expect("episode id");

    let updated = app
        .patch("/api/v1/settings/server")
        .header("X-API-Key", &key)
        .json(json!({
            "transcription_provider": "openai",
            "transcription_api_key": "sk-secret-test-key",
            "transcription_base_url": format!("{}/v1", fixture.base_url),
            "transcription_model": "whisper-1",
            "transcription_language": "ja"
        }))
        .await;
    updated.assert_ok();
    assert_eq!(updated.json()["transcription_api_key"].as_str(), Some(""));
    assert_eq!(updated.json()["transcription_api_key_set"].as_bool(), Some(true));

    let settings = app.get("/api/v1/settings/server").header("X-API-Key", &key).await;
    settings.assert_ok();
    assert_eq!(settings.json()["transcription_api_key"].as_str(), Some(""));
    assert_eq!(settings.json()["transcription_api_key_set"].as_bool(), Some(true));
    assert_eq!(settings.json()["transcription_provider"].as_str(), Some("openai"));

    let test = app
        .post("/api/v1/settings/transcription/test")
        .header("X-API-Key", &key)
        .await;
    test.assert_ok();
    assert_eq!(test.json()["ok"].as_bool(), Some(true));
    assert_eq!(test.json()["provider"].as_str(), Some("openai"));

    let transcribed = app
        .post(format!("/api/v1/episodes/{episode_id}/transcribe"))
        .header("X-API-Key", &key)
        .await;
    transcribed.assert_ok();
    let transcript = &transcribed.json()["transcript"];
    assert_eq!(transcript["source"].as_str(), Some("transcription"));
    assert_eq!(transcript["provider"].as_str(), Some("openai"));
    assert_eq!(transcript["content"].as_str(), Some("Whisper transcription sample"));
    assert_eq!(fixture.transcribe_hits.load(Ordering::SeqCst), 1);

    let search = app
        .get("/api/v1/transcripts/search?q=Whisper")
        .header("X-API-Key", &key)
        .await;
    search.assert_ok();
    assert_eq!(search.header("x-total-count"), Some("1"));
    assert_eq!(
        search.json()[0]["episode_title"].as_str(),
        Some("Episode With Transcript")
    );
}

#[laravel::test(app = app_with_private_urls)]
async fn transcription_should_require_configuration(app: Application) {
    let fixture = spawn_fixture_server().await;
    let key = setup_admin(&app).await;

    let created = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": format!("{}/feed.xml", fixture.base_url) }))
        .await;
    created.assert_status(201);
    let podcast_id = created.json()["id"].as_u64().expect("podcast id");
    let episodes = app
        .get(format!("/api/v1/episodes?podcast_id={podcast_id}"))
        .header("X-API-Key", &key)
        .await;
    let episode_id = episodes.json()[0]["id"].as_u64().expect("episode id");

    let response = app
        .post(format!("/api/v1/episodes/{episode_id}/transcribe"))
        .header("X-API-Key", &key)
        .await;
    response.assert_status(400);
    assert_eq!(
        response.json()["error_code"].as_str(),
        Some("TRANSCRIPTION_NOT_CONFIGURED")
    );
}
