use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;

const FEED_XML_TEMPLATE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Ecosystem Show</title>
    <item>
      <guid>ep-eco-1</guid>
      <title>Streamable Episode</title>
      <enclosure url="{origin}/audio.mp3" length="10" type="audio/mpeg" />
      <itunes:duration>00:01:00</itunes:duration>
    </item>
  </channel>
</rss>"#;

fn app_with_private_urls() -> Application {
    static NEXT_TEST: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_TEST.fetch_add(1, Ordering::SeqCst);
    let data_dir = std::env::temp_dir().join(format!("mion-ecosystem-test-{}-{id}", std::process::id()));
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("DATA_DIR", data_dir.to_string_lossy().to_string())
        .with_env("MEDIA_DIR", data_dir.join("media").to_string_lossy().to_string())
        .create()
}

async fn spawn_media_server() -> (String, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let origin = format!("http://{addr}");
    let feed = Arc::new(
        FEED_XML_TEMPLATE
            .replace(
                "<rss version=\"2.0\">",
                "<rss version=\"2.0\" xmlns:itunes=\"http://www.itunes.com/dtds/podcast-1.0.dtd\">",
            )
            .replace("{origin}", &origin),
    );
    let origin_for_task = origin.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let feed = Arc::clone(&feed);
            let origin = origin_for_task.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let (status, content_type, body) = if req.starts_with("GET /feed.xml") {
                    ("200 OK", "application/rss+xml", feed.as_str().to_string())
                } else if req.starts_with("GET /audio.mp3") {
                    ("200 OK", "audio/mpeg", "0123456789".to_string())
                } else {
                    ("404 Not Found", "text/plain", "no".to_string())
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = &origin;
            });
        }
    });
    (format!("{origin}/feed.xml"), origin)
}

async fn setup_with_episode(app: &Application) -> (String, u64, u64) {
    let (feed_url, _) = spawn_media_server().await;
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
    let created = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": feed_url }))
        .await;
    created.assert_status(201);
    let podcast_id = created.json()["id"].as_u64().expect("podcast id");
    let episodes = app
        .get(format!("/api/v1/episodes?podcast_id={podcast_id}"))
        .header("X-API-Key", &key)
        .await;
    episodes.assert_ok();
    let episode_id = episodes.json()[0]["id"].as_u64().expect("episode id");
    let download = app
        .post(format!("/api/v1/episodes/{episode_id}/download"))
        .header("X-API-Key", &key)
        .await;
    download.assert_status(201);
    (key, podcast_id, episode_id)
}

#[laravel::test(app = app_with_private_urls)]
async fn m3u_playlists_and_cast_sessions_should_stream_media(app: Application) {
    let (key, podcast_id, episode_id) = setup_with_episode(&app).await;

    let library_m3u = app.get("/api/v1/library/m3u").header("X-API-Key", &key).await;
    library_m3u.assert_ok();
    let body = library_m3u.text();
    assert!(body.starts_with("#EXTM3U\n"));
    assert!(body.contains(&format!("/media/{episode_id}")));
    let url_line = body
        .lines()
        .find(|line| line.starts_with("http") && line.contains(&format!("/media/{episode_id}")))
        .expect("stream url line");
    let parsed = Url::parse(url_line.trim()).expect("valid url");
    let token = parsed
        .path_segments()
        .and_then(|mut segments| {
            let mut token = None;
            while let Some(segment) = segments.next() {
                if segment == "players" {
                    token = segments.next().map(ToOwned::to_owned);
                }
            }
            token
        })
        .expect("player token");
    let stream_path = format!("{}?{}", parsed.path(), parsed.query().unwrap_or_default());
    let stream = app.get(&stream_path).header("Range", "bytes=0-3").await;
    stream.assert_status(206);
    assert_eq!(stream.text(), "0123");

    for path in [
        format!("/api/v1/podcasts/{podcast_id}/m3u"),
        "/api/v1/queue/m3u".to_string(),
        "/api/v1/library/m3u".to_string(),
    ] {
        app.get(&path).header("X-API-Key", &key).await.assert_ok();
    }
    let token = &token;
    assert!(!token.is_empty());

    let stream_url = app
        .get(format!("/api/v1/episodes/{episode_id}/stream-url"))
        .header("X-API-Key", &key)
        .await;
    stream_url.assert_ok();
    let stream_body = stream_url.json();
    assert_eq!(stream_body["episode_id"].as_u64(), Some(episode_id));
    let fresh = Url::parse(stream_body["url"].as_str().expect("stream url")).expect("valid url");
    let fresh_path = format!("{}?{}", fresh.path(), fresh.query().unwrap_or_default());
    let fresh_media = app.get(&fresh_path).header("Range", "bytes=0-3").await;
    fresh_media.assert_status(206);
    assert_eq!(fresh_media.text(), "0123");
    app.get("/api/v1/episodes/999999/stream-url")
        .header("X-API-Key", &key)
        .await
        .assert_status(404);

    // Cast session returns a signed media URL that works without headers.
    let session = app
        .post(format!("/api/v1/cast/sessions?episode_id={episode_id}"))
        .header("X-API-Key", &key)
        .await;
    session.assert_ok();
    let session_body = session.json();
    assert_eq!(session_body["episode_id"].as_u64(), Some(episode_id));
    assert_eq!(session_body["content_type"].as_str(), Some("audio/mpeg"));
    let media_url = Url::parse(session_body["media_url"].as_str().expect("media_url")).expect("cast url");
    let cast_path = format!("{}?{}", media_url.path(), media_url.query().unwrap_or_default());
    let cast_media = app.get(&cast_path).header("Range", "bytes=1-3").await;
    cast_media.assert_status(206);
    assert_eq!(cast_media.text(), "123");

    app.get(format!("/api/v1/cast/media/{episode_id}?token=invalid"))
        .await
        .assert_status(403);
    app.get(format!("/api/v1/cast/media/{episode_id}"))
        .await
        .assert_status(403);
    // Cross-episode token reuse is rejected.
    let other_path = cast_path.replace(&format!("/cast/media/{episode_id}"), "/cast/media/999");
    app.get(&other_path).await.assert_status(403);
}

#[laravel::test(app = app_with_private_urls)]
async fn audiobookshelf_compatible_api_should_login_list_and_track_progress(app: Application) {
    let (_key, _podcast_id, episode_id) = setup_with_episode(&app).await;
    let item_id = format!("ep-{episode_id}");

    let status = app.get("/abs/api/status").await;
    status.assert_ok();
    assert_eq!(status.json()["authMethods"][0].as_str(), Some("local"));

    app.get("/abs/api/libraries").await.assert_status(401);

    let login = app
        .post("/abs/api/login")
        .json(json!({ "username": "admin@example.com", "password": "StrongPassword123!" }))
        .await;
    login.assert_ok();
    let token = login.json()["accessToken"].as_str().expect("accessToken").to_string();
    let bearer = format!("Bearer {token}");

    let me = app.get("/abs/api/me").header("Authorization", &bearer).await;
    me.assert_ok();
    assert_eq!(me.json()["user"]["email"].as_str(), Some("admin@example.com"));

    let libraries = app.get("/abs/api/libraries").header("Authorization", &bearer).await;
    libraries.assert_ok();
    assert_eq!(libraries.json()["libraries"][0]["id"].as_str(), Some("mion-podcasts"));

    let items = app
        .get("/abs/api/libraries/mion-podcasts/items?limit=10")
        .header("Authorization", &bearer)
        .await;
    items.assert_ok();
    assert_eq!(items.json()["total"].as_u64(), Some(1));
    assert_eq!(items.json()["results"][0]["id"].as_str(), Some(item_id.as_str()));

    let item = app
        .get(format!("/abs/api/items/{item_id}"))
        .header("Authorization", &bearer)
        .await;
    item.assert_ok();
    assert_eq!(
        item.json()["media"]["metadata"]["title"].as_str(),
        Some("Streamable Episode")
    );

    let search = app
        .get("/abs/api/libraries/mion-podcasts/search?q=Streamable")
        .header("Authorization", &bearer)
        .await;
    search.assert_ok();
    assert_eq!(search.json()["episodes"].as_array().map(Vec::len), Some(1));

    let download = app
        .get(format!("/abs/api/items/{item_id}/download"))
        .header("Authorization", &bearer)
        .header("Range", "bytes=0-3")
        .await;
    download.assert_status(206);
    assert_eq!(download.text(), "0123");

    let progress = app
        .patch(format!("/abs/api/me/progress/{item_id}"))
        .header("Authorization", &bearer)
        .json(json!({ "currentTime": 10, "duration": 60 }))
        .await;
    progress.assert_ok();
    assert_eq!(progress.json()["currentTime"].as_i64(), Some(10));
    assert_eq!(progress.json()["isFinished"].as_bool(), Some(false));

    let fetched = app
        .get(format!("/abs/api/me/progress/{item_id}"))
        .header("Authorization", &bearer)
        .await;
    fetched.assert_ok();
    assert_eq!(fetched.json()["currentTime"].as_i64(), Some(10));

    let finished = app
        .patch(format!("/abs/api/me/progress/{item_id}"))
        .header("Authorization", &bearer)
        .json(json!({ "currentTime": 60, "duration": 60, "isFinished": true }))
        .await;
    finished.assert_ok();
    assert_eq!(finished.json()["isFinished"].as_bool(), Some(true));

    let created_bookmark = app
        .post("/abs/api/me/bookmarks")
        .header("Authorization", &bearer)
        .json(json!({ "libraryItemId": item_id, "time": 12, "title": "Chapter" }))
        .await;
    created_bookmark.assert_status(201);
    let bookmark_id = created_bookmark.json()["id"].as_str().expect("bookmark id").to_string();
    let listed_bookmarks = app.get("/abs/api/me/bookmarks").header("Authorization", &bearer).await;
    listed_bookmarks.assert_ok();
    assert_eq!(listed_bookmarks.json()["total"].as_u64(), Some(1));
    let updated_bookmark = app
        .patch(format!("/abs/api/me/bookmarks/{bookmark_id}"))
        .header("Authorization", &bearer)
        .json(json!({ "time": 30, "title": "Renamed" }))
        .await;
    updated_bookmark.assert_ok();
    assert_eq!(updated_bookmark.json()["time"].as_i64(), Some(30));
    assert_eq!(updated_bookmark.json()["title"].as_str(), Some("Renamed"));
    let me_with_bookmarks = app.get("/abs/api/me").header("Authorization", &bearer).await;
    me_with_bookmarks.assert_ok();
    assert_eq!(
        me_with_bookmarks.json()["user"]["bookmarks"].as_array().map(Vec::len),
        Some(1)
    );
    app.delete(format!("/abs/api/me/bookmarks/{bookmark_id}"))
        .header("Authorization", &bearer)
        .await
        .assert_status(204);

    let created_collection = app
        .post("/abs/api/collections")
        .header("Authorization", &bearer)
        .json(json!({ "libraryId": "mion-podcasts", "name": "Favs" }))
        .await;
    created_collection.assert_status(201);
    let collection_id = created_collection.json()["id"]
        .as_str()
        .expect("collection id")
        .to_string();
    let added_book = app
        .post(format!("/abs/api/collections/{collection_id}/book"))
        .header("Authorization", &bearer)
        .json(json!({ "books": [item_id] }))
        .await;
    added_book.assert_ok();
    assert_eq!(added_book.json()["books"][0].as_str(), Some(item_id.as_str()));
    let renamed_collection = app
        .patch(format!("/abs/api/collections/{collection_id}"))
        .header("Authorization", &bearer)
        .json(json!({ "name": "Favourites" }))
        .await;
    renamed_collection.assert_ok();
    assert_eq!(renamed_collection.json()["name"].as_str(), Some("Favourites"));
    let listed_collections = app.get("/abs/api/collections").header("Authorization", &bearer).await;
    listed_collections.assert_ok();
    assert_eq!(listed_collections.json()["total"].as_u64(), Some(1));
    let removed_book = app
        .delete(format!("/abs/api/collections/{collection_id}/book"))
        .header("Authorization", &bearer)
        .json(json!({ "books": [item_id] }))
        .await;
    removed_book.assert_ok();
    assert_eq!(removed_book.json()["books"].as_array().map(Vec::len), Some(0));
    app.delete(format!("/abs/api/collections/{collection_id}"))
        .header("Authorization", &bearer)
        .await
        .assert_status(204);
}

#[laravel::test(app = app_with_private_urls)]
async fn external_player_url_should_stream_with_signed_token_only(app: Application) {
    let (key, _podcast_id, episode_id) = setup_with_episode(&app).await;
    let issued = app
        .post(format!("/api/v1/episodes/{episode_id}/external-url"))
        .header("X-API-Key", &key)
        .await;
    issued.assert_ok();
    let body = issued.json();
    assert_eq!(body["episode_id"].as_u64(), Some(episode_id));
    assert_eq!(body["expires_in_seconds"].as_u64(), Some(3600));
    let url = Url::parse(body["url"].as_str().expect("external url")).expect("valid url");
    let path = format!("{}?{}", url.path(), url.query().unwrap_or_default());
    let media = app.get(&path).header("Range", "bytes=0-3").await;
    media.assert_status(206);
    assert_eq!(media.text(), "0123");

    app.get(format!("/api/v1/external/media/{episode_id}"))
        .await
        .assert_status(403);
    app.get(format!("/api/v1/external/media/{episode_id}?token=invalid"))
        .await
        .assert_status(403);
    let other_path = path.replace(&format!("/external/media/{episode_id}"), "/external/media/999999");
    app.get(&other_path).await.assert_status(403);
    app.post("/api/v1/episodes/999999/external-url")
        .header("X-API-Key", &key)
        .await
        .assert_status(404);
}
