use app::models::{ApiKey, ProgressUpdateReceipt, User};
use app::support::auth::{API_KEY_PREFIX, generate_token};
use laravel::model::create;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_two_episode_feed() -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback listener should bind");
    let addr = listener.local_addr().expect("listener should have local addr");

    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
          <channel>
            <title>Mion Listening Show</title>
            <itunes:image href="https://example.com/cover.jpg" />
            <item>
              <guid>ep-1</guid>
              <title>First Episode</title>
              <description>First notes about coffee brewing</description>
              <itunes:duration>1000</itunes:duration>
              <enclosure url="http://{addr}/ep1.mp3" length="10000" type="audio/mpeg" />
            </item>
            <item>
              <guid>ep-2</guid>
              <title>Second Episode</title>
              <itunes:duration>600</itunes:duration>
              <enclosure url="http://{addr}/ep2.mp3" length="6000" type="audio/mpeg" />
            </item>
          </channel>
        </rss>"#
    );

    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let xml = xml.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/rss+xml\r\nContent-Length: {}\r\n\r\n{xml}",
                    xml.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    });

    format!("http://{addr}/feed.xml")
}

fn app_with_private_urls() -> Application {
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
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

#[laravel::test(app = app_with_private_urls)]
async fn progress_queue_playlists_and_stats_should_work_end_to_end(app: Application) {
    let feed_url = spawn_two_episode_feed().await;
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
    let ep_list = episodes.json();
    let ep_array = ep_list.as_array().expect("episodes array");
    let ep1 = ep_array
        .iter()
        .find(|e| e["guid"].as_str() == Some("ep-1"))
        .expect("ep-1")["id"]
        .as_u64()
        .expect("ep1 id");
    let ep2 = ep_array
        .iter()
        .find(|e| e["guid"].as_str() == Some("ep-2"))
        .expect("ep-2")["id"]
        .as_u64()
        .expect("ep2 id");

    // Share links have no expiry by default, honor an explicit TTL, and can be revoked.
    let share = app
        .post(format!("/api/v1/episodes/{ep1}/shares"))
        .header("X-API-Key", &key)
        .json(json!({}))
        .await;
    share.assert_status(201);
    assert_eq!(share.json()["expires_at"], serde_json::Value::Null);
    let share_id = share.json()["id"].as_u64().expect("share id");
    let share_token = share.json()["token"].as_str().expect("share token").to_string();

    let public_share = app.get(format!("/api/v1/shares/{share_token}")).await;
    public_share.assert_ok();
    assert_eq!(public_share.json()["expires_at"], serde_json::Value::Null);

    let zero_ttl_share = app
        .post(format!("/api/v1/episodes/{ep1}/shares"))
        .header("X-API-Key", &key)
        .json(json!({ "expires_in_seconds": 0 }))
        .await;
    zero_ttl_share.assert_status(201);
    assert_eq!(zero_ttl_share.json()["expires_at"], serde_json::Value::Null);

    let timed_share = app
        .post(format!("/api/v1/episodes/{ep1}/shares"))
        .header("X-API-Key", &key)
        .json(json!({ "expires_in_seconds": 120 }))
        .await;
    timed_share.assert_status(201);
    assert!(timed_share.json()["expires_at"].as_i64().is_some());

    app.delete(format!("/api/v1/episodes/{ep1}/shares/{share_id}"))
        .header("X-API-Key", &key)
        .await
        .assert_status(204);
    app.get(format!("/api/v1/shares/{share_token}"))
        .await
        .assert_status(404);

    // Playlist creation & bulk enqueue for continuous playback.
    let playlist = app
        .post("/api/v1/playlists")
        .header("X-API-Key", &key)
        .json(json!({ "name": "Commute" }))
        .await;
    playlist.assert_status(201);
    let playlist_id = playlist.json()["id"].as_u64().expect("playlist id");

    app.post(format!("/api/v1/playlists/{playlist_id}/items"))
        .header("X-API-Key", &key)
        .json(json!({ "episode_id": ep1 }))
        .await
        .assert_status(201);
    app.post(format!("/api/v1/playlists/{playlist_id}/items"))
        .header("X-API-Key", &key)
        .json(json!({ "episode_id": ep2 }))
        .await
        .assert_status(201);

    app.post(format!("/api/v1/playlists/{playlist_id}/queue"))
        .header("X-API-Key", &key)
        .json(json!({ "mode": "append" }))
        .await
        .assert_ok()
        .assert_json(json!({ "enqueued": 2 }));

    // Bulk enqueue preserves playlist order (ep1 first).
    let queue_playlist = app.get("/api/v1/queue").header("X-API-Key", &key).await;
    queue_playlist.assert_ok();
    let playlist_items = queue_playlist.json();
    assert_eq!(playlist_items["items"][0]["episode"]["id"].as_u64(), Some(ep1));
    assert_eq!(playlist_items["items"][1]["episode"]["id"].as_u64(), Some(ep2));

    // Appending moves the episode to the end of the queue (FIFO).
    app.post("/api/v1/queue")
        .header("X-API-Key", &key)
        .json(json!({ "episode_id": ep2, "mode": "append" }))
        .await
        .assert_status(201);

    let appended = app.get("/api/v1/queue").header("X-API-Key", &key).await;
    appended.assert_ok();
    let appended_items = appended.json();
    assert_eq!(appended_items["items"][0]["episode"]["id"].as_u64(), Some(ep1));
    assert_eq!(appended_items["items"][1]["episode"]["id"].as_u64(), Some(ep2));

    // play_next moves ep2 ahead of ep1.
    app.post("/api/v1/queue")
        .header("X-API-Key", &key)
        .json(json!({ "episode_id": ep2, "mode": "play_next" }))
        .await
        .assert_status(201);

    let queue_before = app.get("/api/v1/queue").header("X-API-Key", &key).await;
    queue_before.assert_ok();
    assert_eq!(queue_before.json()["items"][0]["episode"]["id"].as_u64(), Some(ep2));
    assert_eq!(
        queue_before.json()["items"][0]["episode"]["image_url"].as_str(),
        Some("https://example.com/cover.jpg")
    );
    assert_eq!(queue_before.json()["total_remaining_seconds"].as_i64(), Some(1600));

    // Report batch progress with a 1-hour skewed client clock; finishing ep2 removes it from queue.
    let sent_at = 1_700_003_600_000_i64;
    let progress = app
        .post("/api/v1/progress")
        .header("X-API-Key", &key)
        .json(json!({
            "sent_at": sent_at,
            "client": "web",
            "updates": [
                {
                    "episode_id": ep2,
                    "position": 600,
                    "at": sent_at - 10_000,
                    "listened": 450,
                    "duration": 600,
                    "finished": true,
                    "speed_saved": 150,
                    "skip_saved": 30
                },
                {
                    "episode_id": ep1,
                    "position": 200,
                    "at": sent_at - 60_000,
                    "listened": 200,
                    "duration": 1000
                }
            ]
        }))
        .await;
    progress.assert_ok();
    assert_eq!(progress.json()["results"][0]["completed"].as_bool(), Some(true));

    // Stale update for ep2 must be ignored by Last-Write-Wins.
    let stale = app
        .post("/api/v1/progress")
        .header("X-API-Key", &key)
        .json(json!({
            "sent_at": sent_at,
            "client": "mobile",
            "updates": [
                {
                    "episode_id": ep2,
                    "position": 10,
                    "at": sent_at - 3_600_000,
                    "duration": 600
                }
            ]
        }))
        .await;
    stale.assert_ok();
    assert_eq!(stale.json()["results"][0]["applied"].as_bool(), Some(false));
    assert_eq!(stale.json()["results"][0]["position"].as_i64(), Some(600));

    // Finished ep2 should have been auto-removed from queue, leaving ep1 (800s left).
    let queue_after = app.get("/api/v1/queue").header("X-API-Key", &key).await;
    queue_after.assert_ok();
    assert_eq!(queue_after.json()["items"].as_array().expect("items").len(), 1);
    assert_eq!(queue_after.json()["items"][0]["episode"]["id"].as_u64(), Some(ep1));
    assert_eq!(queue_after.json()["total_remaining_seconds"].as_i64(), Some(800));

    // Stats overview reflects listening time, saved time, and completed count.
    let stats = app.get("/api/v1/stats/overview").header("X-API-Key", &key).await;
    stats.assert_ok();
    assert_eq!(stats.json()["total_seconds"].as_i64(), Some(650));
    assert_eq!(stats.json()["speed_saved_seconds"].as_i64(), Some(150));
    assert_eq!(stats.json()["skip_saved_seconds"].as_i64(), Some(30));
    assert_eq!(stats.json()["year_review"]["completed_episodes"].as_u64(), Some(1));
    assert_eq!(
        stats.json()["top_podcasts"][0]["title"].as_str(),
        Some("Mion Listening Show")
    );
}

#[laravel::test(app = app_with_private_urls)]
async fn playlist_detail_inbox_triage_notes_search_and_jobs_should_work(app: Application) {
    let feed_url = spawn_two_episode_feed().await;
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
    let ep_list = episodes.json();
    let ep_array = ep_list.as_array().expect("episodes array");
    let ep1 = ep_array
        .iter()
        .find(|e| e["guid"].as_str() == Some("ep-1"))
        .expect("ep-1")["id"]
        .as_u64()
        .expect("ep1 id");
    let ep2 = ep_array
        .iter()
        .find(|e| e["guid"].as_str() == Some("ep-2"))
        .expect("ep-2")["id"]
        .as_u64()
        .expect("ep2 id");

    // Playlist detail includes episodes with artwork fallback, and reorder works.
    let playlist = app
        .post("/api/v1/playlists")
        .header("X-API-Key", &key)
        .json(json!({ "name": "Triage" }))
        .await;
    playlist.assert_status(201);
    let playlist_id = playlist.json()["id"].as_u64().expect("playlist id");
    for episode_id in [ep1, ep2] {
        app.post(format!("/api/v1/playlists/{playlist_id}/items"))
            .header("X-API-Key", &key)
            .json(json!({ "episode_id": episode_id }))
            .await
            .assert_status(201);
    }
    let detail = app
        .get(format!("/api/v1/playlists/{playlist_id}"))
        .header("X-API-Key", &key)
        .await;
    detail.assert_ok();
    assert_eq!(detail.json()["items"].as_array().expect("items").len(), 2);
    assert_eq!(
        detail.json()["items"][0]["episode"]["image_url"].as_str(),
        Some("https://example.com/cover.jpg")
    );
    app.put(format!("/api/v1/playlists/{playlist_id}/reorder"))
        .header("X-API-Key", &key)
        .json(json!({ "episode_ids": [ep2, ep1] }))
        .await
        .assert_ok();
    let reordered = app
        .get(format!("/api/v1/playlists/{playlist_id}"))
        .header("X-API-Key", &key)
        .await;
    reordered.assert_ok();
    assert_eq!(reordered.json()["items"][0]["episode_id"].as_u64(), Some(ep2));
    assert_eq!(reordered.json()["items"][1]["episode_id"].as_u64(), Some(ep1));

    // Inbox lists unplayed episodes, archive moves them out, unarchive restores them.
    let inbox = app.get("/api/v1/inbox").header("X-API-Key", &key).await;
    inbox.assert_ok();
    assert_eq!(inbox.json()["total"].as_u64(), Some(2));
    assert_eq!(
        inbox.json()["items"][0]["image_url"].as_str(),
        Some("https://example.com/cover.jpg")
    );
    app.post("/api/v1/inbox/archive")
        .header("X-API-Key", &key)
        .json(json!({ "episode_ids": [ep1] }))
        .await
        .assert_ok();
    let inbox_after = app.get("/api/v1/inbox").header("X-API-Key", &key).await;
    inbox_after.assert_ok();
    assert_eq!(inbox_after.json()["total"].as_u64(), Some(1));
    let archived = app.get("/api/v1/inbox?view=archived").header("X-API-Key", &key).await;
    archived.assert_ok();
    assert_eq!(archived.json()["total"].as_u64(), Some(1));
    assert_eq!(archived.json()["items"][0]["id"].as_u64(), Some(ep1));
    app.post("/api/v1/inbox/unarchive")
        .header("X-API-Key", &key)
        .json(json!({ "episode_ids": [ep1] }))
        .await
        .assert_ok();
    let inbox_restored = app.get("/api/v1/inbox").header("X-API-Key", &key).await;
    inbox_restored.assert_ok();
    assert_eq!(inbox_restored.json()["total"].as_u64(), Some(2));

    // Show notes search matches description text and reports total count.
    let notes = app.get("/api/v1/notes/search?q=coffee").header("X-API-Key", &key).await;
    notes.assert_ok();
    notes.assert_header("x-total-count", "1");
    assert_eq!(notes.json()[0]["episode_id"].as_u64(), Some(ep1));
    assert_eq!(
        notes.json()[0]["image_url"].as_str(),
        Some("https://example.com/cover.jpg")
    );

    // Download job listing starts empty.
    let jobs = app.get("/api/v1/jobs").header("X-API-Key", &key).await;
    jobs.assert_ok();
    assert!(jobs.json().as_array().expect("jobs array").is_empty());
}

#[laravel::test(app = app_with_private_urls)]
async fn progress_flushes_should_merge_into_history_sessions(app: Application) {
    let feed_url = spawn_two_episode_feed().await;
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
    let ep_list = episodes.json();
    let ep1 = ep_list
        .as_array()
        .expect("episodes array")
        .iter()
        .find(|e| e["guid"].as_str() == Some("ep-1"))
        .expect("ep-1")["id"]
        .as_u64()
        .expect("ep1 id");
    let ep2 = ep_list
        .as_array()
        .expect("episodes array")
        .iter()
        .find(|e| e["guid"].as_str() == Some("ep-2"))
        .expect("ep-2")["id"]
        .as_u64()
        .expect("ep2 id");

    let sent_at = 1_700_003_600_000_i64;
    // Four 15-second flushes in one contiguous session (total 60s).
    for (index, position) in [15_i64, 30, 45, 60].into_iter().enumerate() {
        let age_secs = 4000 - 15 * i64::try_from(index).expect("index");
        let progress = app
            .post("/api/v1/progress")
            .header("X-API-Key", &key)
            .json(json!({
                "sent_at": sent_at,
                "client": "web",
                "updates": [{
                    "episode_id": ep1,
                    "position": position,
                    "at": sent_at - age_secs * 1000,
                    "listened": 15,
                    "duration": 1000
                }]
            }))
            .await;
        progress.assert_ok();
    }

    let history = app.get("/api/v1/history").header("X-API-Key", &key).await;
    history.assert_ok();
    assert_eq!(history.json()["total"].as_u64(), Some(1));
    assert_eq!(history.json()["items"][0]["episode_id"].as_u64(), Some(ep1));
    assert_eq!(history.json()["items"][0]["delta_seconds"].as_i64(), Some(60));

    let stats = app.get("/api/v1/stats/overview").header("X-API-Key", &key).await;
    stats.assert_ok();
    assert_eq!(stats.json()["total_seconds"].as_i64(), Some(60));
    assert_eq!(stats.json()["session_count"].as_u64(), Some(1));

    // A stale retry must not create another session or add listening time.
    let stale = app
        .post("/api/v1/progress")
        .header("X-API-Key", &key)
        .json(json!({
            "sent_at": sent_at,
            "client": "web",
            "updates": [{
                "episode_id": ep1,
                "position": 10,
                "at": sent_at - 5_000 * 1000,
                "listened": 15,
                "duration": 1000
            }]
        }))
        .await;
    stale.assert_ok();
    assert_eq!(stale.json()["results"][0]["applied"].as_bool(), Some(false));

    // A later resume after more than 30 minutes starts a new session (2 x 30s = 60s).
    for (age_secs, position) in [(60_i64, 120_i64), (0, 150)] {
        let progress = app
            .post("/api/v1/progress")
            .header("X-API-Key", &key)
            .json(json!({
                "sent_at": sent_at,
                "client": "web",
                "updates": [{
                    "episode_id": ep1,
                    "position": position,
                    "at": sent_at - age_secs * 1000,
                    "listened": 30,
                    "duration": 1000
                }]
            }))
            .await;
        progress.assert_ok();
    }

    let history_after = app.get("/api/v1/history").header("X-API-Key", &key).await;
    history_after.assert_ok();
    assert_eq!(history_after.json()["total"].as_u64(), Some(2));
    assert_eq!(history_after.json()["items"][0]["delta_seconds"].as_i64(), Some(60));
    assert_eq!(history_after.json()["items"][1]["delta_seconds"].as_i64(), Some(60));

    let stats_after = app.get("/api/v1/stats/overview").header("X-API-Key", &key).await;
    stats_after.assert_ok();
    assert_eq!(stats_after.json()["total_seconds"].as_i64(), Some(120));
    assert_eq!(stats_after.json()["session_count"].as_u64(), Some(2));

    // Short sessions under 60 seconds are still recorded and returned by history.
    app.post("/api/v1/progress")
        .header("X-API-Key", &key)
        .json(json!({
            "sent_at": sent_at,
            "client": "web",
            "updates": [{
                "episode_id": ep2,
                "position": 30,
                "at": sent_at,
                "listened": 30,
                "duration": 600
            }]
        }))
        .await
        .assert_ok();
    let history_short = app.get("/api/v1/history").header("X-API-Key", &key).await;
    history_short.assert_ok();
    assert_eq!(history_short.json()["total"].as_u64(), Some(3));
    assert!(
        history_short.json()["items"]
            .as_array()
            .expect("history items")
            .iter()
            .any(|item| item["episode_id"].as_u64() == Some(ep2) && item["delta_seconds"].as_i64() == Some(30))
    );
}

async fn create_user_with_key() -> String {
    let user = User::factory().create().await.expect("user");
    let token = generate_token(API_KEY_PREFIX);
    create!(ApiKey {
        user_id: user.id,
        name: "Test key",
        key_prefix: &token.prefix,
        key_hash: &token.hash,
    })
    .await
    .expect("api key");
    token.plaintext
}

#[laravel::test(app = app_with_private_urls)]
async fn episode_bookmarks_should_crud_and_scope_users(app: Application) {
    let feed_url = spawn_two_episode_feed().await;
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
    let ep1 = episodes.json().as_array().expect("episodes")[0]["id"]
        .as_u64()
        .expect("episode id");

    let first = app
        .post(format!("/api/v1/episodes/{ep1}/bookmarks"))
        .header("X-API-Key", &key)
        .json(json!({ "position_seconds": 125, "note": "  Deep dive  " }))
        .await;
    first.assert_status(201);
    let first_id = first.json()["id"].as_u64().expect("bookmark id");
    assert_eq!(first.json()["position_seconds"].as_i64(), Some(125));
    assert_eq!(first.json()["note"].as_str(), Some("Deep dive"));

    let second = app
        .post(format!("/api/v1/episodes/{ep1}/bookmarks"))
        .header("X-API-Key", &key)
        .json(json!({ "position_seconds": 30 }))
        .await;
    second.assert_status(201);
    assert_eq!(second.json()["note"], serde_json::Value::Null);

    let list = app
        .get(format!("/api/v1/episodes/{ep1}/bookmarks"))
        .header("X-API-Key", &key)
        .await;
    list.assert_ok();
    let items = list.json();
    assert_eq!(items.as_array().expect("bookmarks").len(), 2);
    assert_eq!(items[0]["position_seconds"].as_i64(), Some(30));
    assert_eq!(items[1]["position_seconds"].as_i64(), Some(125));

    // The cross-episode listing embeds episode metadata for playback.
    let all = app.get("/api/v1/bookmarks").header("X-API-Key", &key).await;
    all.assert_ok();
    let all_items = all.json();
    assert_eq!(all_items.as_array().expect("all bookmarks").len(), 2);
    assert_eq!(all_items[0]["episode"]["id"].as_u64(), Some(ep1));

    // Re-posting an existing position updates its note without duplicating.
    let duplicate = app
        .post(format!("/api/v1/episodes/{ep1}/bookmarks"))
        .header("X-API-Key", &key)
        .json(json!({ "position_seconds": 125, "note": "Updated" }))
        .await;
    duplicate.assert_ok();
    assert_eq!(duplicate.json()["id"].as_u64(), Some(first_id));
    let after_duplicate = app
        .get(format!("/api/v1/episodes/{ep1}/bookmarks"))
        .header("X-API-Key", &key)
        .await;
    after_duplicate.assert_ok();
    assert!(
        after_duplicate
            .json()
            .as_array()
            .expect("bookmarks")
            .iter()
            .any(|item| item["position_seconds"].as_i64() == Some(125) && item["note"].as_str() == Some("Updated"))
    );

    let patched = app
        .patch(format!("/api/v1/episodes/{ep1}/bookmarks/{first_id}"))
        .header("X-API-Key", &key)
        .json(json!({ "note": "Edited" }))
        .await;
    patched.assert_ok();
    assert_eq!(patched.json()["note"].as_str(), Some("Edited"));
    assert_eq!(patched.json()["position_seconds"].as_i64(), Some(125));

    let cleared = app
        .patch(format!("/api/v1/episodes/{ep1}/bookmarks/{first_id}"))
        .header("X-API-Key", &key)
        .json(json!({ "note": "   " }))
        .await;
    cleared.assert_ok();
    assert_eq!(cleared.json()["note"], serde_json::Value::Null);
    let after_clear = app
        .get(format!("/api/v1/episodes/{ep1}/bookmarks"))
        .header("X-API-Key", &key)
        .await;
    after_clear.assert_ok();
    assert!(
        after_clear
            .json()
            .as_array()
            .expect("bookmarks")
            .iter()
            .any(|item| item["position_seconds"].as_i64() == Some(125) && item["note"].is_null())
    );

    app.post(format!("/api/v1/episodes/{ep1}/bookmarks"))
        .header("X-API-Key", &key)
        .json(json!({ "position_seconds": -1 }))
        .await
        .assert_status(400);
    app.post(format!("/api/v1/episodes/{ep1}/bookmarks"))
        .header("X-API-Key", &key)
        .json(json!({ "position_seconds": 5, "note": "x".repeat(2001) }))
        .await
        .assert_status(400);

    // Bookmarks are private to their owner and the accessible library.
    let other_key = create_user_with_key().await;
    app.get(format!("/api/v1/episodes/{ep1}/bookmarks"))
        .header("X-API-Key", &other_key)
        .await
        .assert_status(404);
    app.patch(format!("/api/v1/episodes/{ep1}/bookmarks/{first_id}"))
        .header("X-API-Key", &other_key)
        .json(json!({ "note": "nope" }))
        .await
        .assert_status(404);
    app.delete(format!("/api/v1/episodes/{ep1}/bookmarks/{first_id}"))
        .header("X-API-Key", &other_key)
        .await
        .assert_status(404);

    app.delete(format!("/api/v1/episodes/{ep1}/bookmarks/{first_id}"))
        .header("X-API-Key", &key)
        .await
        .assert_status(204);
    let after = app
        .get(format!("/api/v1/episodes/{ep1}/bookmarks"))
        .header("X-API-Key", &key)
        .await;
    after.assert_ok();
    assert_eq!(after.json().as_array().expect("bookmarks").len(), 1);

    // Importing bookmarks matches by episode guid and skips unknown or invalid entries.
    let imported = app
        .post("/api/v1/bookmarks/import")
        .header("X-API-Key", &key)
        .json(json!({
            "bookmarks": [
                { "episode_guid": "ep-2", "position_seconds": 300, "note": "Imported" },
                { "episode_id": 999_999, "position_seconds": 10 },
                { "position_seconds": 5 }
            ]
        }))
        .await;
    imported.assert_ok();
    assert_eq!(imported.json()["imported"].as_u64(), Some(1));
    assert_eq!(imported.json()["skipped"].as_u64(), Some(2));
    let after_import = app
        .get(format!("/api/v1/episodes/{ep1}/bookmarks"))
        .header("X-API-Key", &key)
        .await;
    after_import.assert_ok();
    let imported_items = after_import.json();
    assert_eq!(imported_items.as_array().expect("bookmarks").len(), 2);
    assert!(
        imported_items
            .as_array()
            .expect("bookmarks")
            .iter()
            .any(|item| item["position_seconds"].as_i64() == Some(300) && item["note"].as_str() == Some("Imported"))
    );
}

#[laravel::test(app = app_with_private_urls)]
async fn listening_events_and_progress_positions_sync_bidirectionally(app: Application) {
    let feed_url = spawn_two_episode_feed().await;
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
    let ep1 = episodes.json()[0]["id"].as_u64().expect("ep1 id");
    let ep2 = episodes.json()[1]["id"].as_u64().expect("ep2 id");

    // Progress upload records both the position and a listening event.
    let progress = app
        .post("/api/v1/progress")
        .header("X-API-Key", &key)
        .json(json!({
            "client": "mobile",
            "updates": [
                { "episode_id": ep1, "position": 120, "duration": 1000, "listened": 30, "finished": false }
            ]
        }))
        .await;
    progress.assert_ok();

    // The mobile client can pull playback positions with a server timestamp for skew handling.
    let positions = app.get("/api/v1/progress").header("X-API-Key", &key).await;
    positions.assert_ok();
    let positions_json = positions.json();
    assert!(positions_json["server_time_ms"].as_i64().unwrap_or(0) > 0);
    let items = positions_json["items"].as_array().expect("positions");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["episode_id"].as_u64(), Some(ep1));
    assert_eq!(items[0]["position_seconds"].as_i64(), Some(120));
    assert_eq!(items[0]["completed"].as_bool(), Some(false));
    assert!(items[0]["observed_at"].as_i64().is_some());

    // Batch listening-event import is idempotent per client_event_id.
    let batch = app
        .post("/api/v1/listening-events")
        .header("X-API-Key", &key)
        .json(json!({
            "client": "mobile",
            "events": [
                { "client_event_id": "dev-a:1", "episode_id": ep1, "delta_seconds": 45 },
                { "client_event_id": "dev-a:2", "episode_id": ep2, "delta_seconds": 15 }
            ]
        }))
        .await;
    batch.assert_ok();
    assert_eq!(batch.json()["inserted"].as_u64(), Some(2));

    let duplicate = app
        .post("/api/v1/listening-events")
        .header("X-API-Key", &key)
        .json(json!({
            "client": "mobile",
            "events": [
                { "client_event_id": "dev-a:1", "episode_id": ep1, "delta_seconds": 45 }
            ]
        }))
        .await;
    duplicate.assert_ok();
    assert_eq!(duplicate.json()["inserted"].as_u64(), Some(0));
    assert_eq!(duplicate.json()["results"][0]["duplicate"].as_bool(), Some(true));

    let inaccessible = app
        .post("/api/v1/listening-events")
        .header("X-API-Key", &create_user_with_key().await)
        .json(json!({
            "events": [
                { "client_event_id": "other:1", "episode_id": ep1, "delta_seconds": 45 }
            ]
        }))
        .await;
    inaccessible.assert_ok();
    assert_eq!(inaccessible.json()["inserted"].as_u64(), Some(0));

    let first_page = app
        .get("/api/v1/listening-events?limit=2")
        .header("X-API-Key", &key)
        .await;
    first_page.assert_ok();
    assert_eq!(first_page.json()["items"].as_array().expect("items").len(), 2);
    assert_eq!(first_page.json()["has_more"].as_bool(), Some(true));
    let cursor = first_page.json()["next_after_id"].as_u64().expect("cursor");
    let second_page = app
        .get(format!("/api/v1/listening-events?after_id={cursor}&limit=2"))
        .header("X-API-Key", &key)
        .await;
    second_page.assert_ok();
    assert_eq!(second_page.json()["items"].as_array().expect("items").len(), 1);
    assert_eq!(second_page.json()["has_more"].as_bool(), Some(false));
    assert_eq!(
        second_page.json()["items"][0]["client_event_id"].as_str(),
        Some("dev-a:2")
    );

    let stats = app
        .get("/api/v1/stats/overview?year=all")
        .header("X-API-Key", &key)
        .await;
    stats.assert_ok();
    assert_eq!(stats.json()["total_seconds"].as_i64(), Some(90));
}

#[laravel::test(app = app_with_private_urls)]
async fn progress_updates_with_the_same_update_id_are_not_counted_twice(app: Application) {
    let feed_url = spawn_two_episode_feed().await;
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
    let ep1 = episodes.json()[0]["id"].as_u64().expect("ep1 id");

    let payload = json!({
        "client": "mobile",
        "updates": [
            { "id": "mobile-update-1", "episode_id": ep1, "position": 120, "duration": 1000, "listened": 30, "finished": false }
        ]
    });
    let first = app
        .post("/api/v1/progress")
        .header("X-API-Key", &key)
        .json(payload.clone())
        .await;
    first.assert_ok();
    assert_eq!(first.json()["results"][0]["applied"].as_bool(), Some(true));

    let duplicate = app
        .post("/api/v1/progress")
        .header("X-API-Key", &key)
        .json(payload)
        .await;
    duplicate.assert_ok();
    assert_eq!(duplicate.json()["results"][0]["duplicate"].as_bool(), Some(true));
    assert_eq!(duplicate.json()["results"][0]["applied"].as_bool(), Some(false));
    assert_eq!(duplicate.json()["results"][0]["position"].as_i64(), Some(120));

    // A claimed-but-unfinished receipt (in-flight duplicate) must not re-apply the update.
    let admin = User::first_where(User::email.eq("admin@example.com"))
        .await
        .expect("admin query")
        .expect("admin user");
    laravel::model::create!(ProgressUpdateReceipt {
        user_id: admin.id,
        update_id: "mobile-update-in-flight",
        result_json: None::<String>,
    })
    .await
    .expect("insert in-flight receipt");
    let inflight = app
        .post("/api/v1/progress")
        .header("X-API-Key", &key)
        .json(json!({
            "client": "mobile",
            "updates": [
                { "update_id": "mobile-update-in-flight", "episode_id": ep1, "position": 200, "duration": 1000, "listened": 25, "finished": false }
            ]
        }))
        .await;
    inflight.assert_ok();
    assert_eq!(inflight.json()["results"][0]["duplicate"].as_bool(), Some(true));
    assert_eq!(inflight.json()["results"][0]["applied"].as_bool(), Some(false));

    let stats = app
        .get("/api/v1/stats/overview?year=all")
        .header("X-API-Key", &key)
        .await;
    stats.assert_ok();
    assert_eq!(stats.json()["total_seconds"].as_i64(), Some(30));
}

#[laravel::test(app = app_with_private_urls)]
async fn onboarding_should_track_setup_steps(app: Application) {
    let feed_url = spawn_two_episode_feed().await;
    let key = setup_admin(&app).await;

    let initial = app.get("/api/v1/onboarding").header("X-API-Key", &key).await;
    initial.assert_ok();
    assert_eq!(initial.json()["completed"].as_bool(), Some(false));
    assert_eq!(initial.json()["steps"]["add_podcast"].as_bool(), Some(false));
    assert_eq!(initial.json()["steps"]["auto_download"].as_bool(), Some(false));
    assert_eq!(initial.json()["steps"]["notifications"].as_bool(), Some(false));

    let podcast = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": feed_url }))
        .await;
    podcast.assert_status(201);
    let podcast_id = podcast.json()["id"].as_u64().expect("podcast id");
    app.patch(format!("/api/v1/podcasts/{podcast_id}/settings"))
        .header("X-API-Key", &key)
        .json(json!({ "auto_download": true }))
        .await
        .assert_ok();

    let midway = app.get("/api/v1/onboarding").header("X-API-Key", &key).await;
    midway.assert_ok();
    assert_eq!(midway.json()["completed"].as_bool(), Some(false));
    assert_eq!(midway.json()["steps"]["add_podcast"].as_bool(), Some(true));
    assert_eq!(midway.json()["steps"]["auto_download"].as_bool(), Some(true));
    assert_eq!(midway.json()["steps"]["notifications"].as_bool(), Some(false));

    app.post("/api/v1/push/subscriptions")
        .header("X-API-Key", &key)
        .json(json!({
            "endpoint": "http://127.0.0.1:9/push",
            "keys": {
                "p256dh": "BH1HTeKM7-NwaLGHEqxeu2IamQaVVLkcsFHPIHmsCnqxcBHPQBprF41bEMOr3O1hUQ2jU1opNEm1F_lZV_sxMP8",
                "auth": "sBXU5_tIYz-5w7G2B25BEw"
            }
        }))
        .await
        .assert_status(201);

    let completed = app.get("/api/v1/onboarding").header("X-API-Key", &key).await;
    completed.assert_ok();
    assert_eq!(completed.json()["completed"].as_bool(), Some(true));
    assert_eq!(completed.json()["steps"]["notifications"].as_bool(), Some(true));
}
