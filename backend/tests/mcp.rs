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
            <title>Mion MCP Show</title>
            <item>
              <guid>mcp-ep-1</guid>
              <title>MCP Episode One</title>
              <itunes:duration>300</itunes:duration>
              <enclosure url="http://{addr}/ep1.mp3" length="10000" type="audio/mpeg" />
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

async fn rpc(app: &Application, key: &str, method: &str, params: serde_json::Value) -> serde_json::Value {
    let response = app
        .post("/api/v1/mcp")
        .header("X-API-Key", key)
        .json(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": method,
            "params": params,
        }))
        .await;
    response.assert_ok();
    response.json()
}

async fn call_tool(app: &Application, key: &str, name: &str, arguments: serde_json::Value) -> serde_json::Value {
    let response = rpc(app, key, "tools/call", json!({ "name": name, "arguments": arguments })).await;
    let result = &response["result"];
    assert_eq!(result["isError"].as_bool(), Some(false), "tool error: {result}");
    let text = result["content"][0]["text"].as_str().expect("tool content text");
    serde_json::from_str(text).expect("tool text should be JSON")
}

#[laravel::test(app = app_with_private_urls)]
async fn mcp_should_list_and_call_tools(app: Application) {
    let feed_url = spawn_two_episode_feed().await;
    let key = setup_admin(&app).await;

    let info = app.get("/api/v1/mcp").header("X-API-Key", &key).await;
    info.assert_ok();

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
    let ep_id = episodes.json()[0]["id"].as_u64().expect("episode id");

    let playlist = app
        .post("/api/v1/playlists")
        .header("X-API-Key", &key)
        .json(json!({ "name": "MCP Mix" }))
        .await;
    playlist.assert_status(201);
    let playlist_id = playlist.json()["id"].as_u64().expect("playlist id");
    app.post(format!("/api/v1/playlists/{playlist_id}/items"))
        .header("X-API-Key", &key)
        .json(json!({ "episode_id": ep_id }))
        .await
        .assert_status(201);

    // tools/list exposes the expanded tool set.
    let list = rpc(&app, &key, "tools/list", json!({})).await;
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    for expected in [
        "list_podcasts",
        "list_episodes",
        "get_episode",
        "get_queue",
        "add_to_queue",
        "remove_from_queue",
        "clear_queue",
        "toggle_favorite",
        "get_listening_stats",
        "subscribe_podcast",
        "unsubscribe_podcast",
        "refresh_podcast",
        "list_playlists",
        "get_playlist",
        "search_transcripts",
        "get_episode_transcript",
        "list_bookmarks",
        "add_bookmark",
        "delete_bookmark",
        "create_playlist",
        "add_to_playlist",
        "remove_from_playlist",
        "delete_playlist",
        "archive_inbox",
        "mark_episode_played",
        "create_smart_playlist",
        "enqueue_smart_playlist",
    ] {
        assert!(names.contains(&expected), "missing tool {expected} in {names:?}");
    }

    // Podcast listing / episode search.
    let podcasts = call_tool(&app, &key, "list_podcasts", json!({ "q": "mcp" })).await;
    assert_eq!(podcasts.as_array().map(Vec::len), Some(1));
    let found = call_tool(&app, &key, "list_episodes", json!({ "q": "one" })).await;
    assert_eq!(found[0]["id"].as_u64(), Some(ep_id));

    // Queue mutations.
    let queued = call_tool(&app, &key, "add_to_queue", json!({ "episode_id": ep_id })).await;
    assert_eq!(queued["items"].as_array().map(Vec::len), Some(1));
    let after_remove = call_tool(&app, &key, "remove_from_queue", json!({ "episode_id": ep_id })).await;
    assert_eq!(after_remove["items"].as_array().map(Vec::len), Some(0));
    let _ = call_tool(&app, &key, "add_to_queue", json!({ "episode_id": ep_id })).await;
    let cleared = call_tool(&app, &key, "clear_queue", json!({})).await;
    assert_eq!(cleared["cleared"].as_bool(), Some(true));
    let queue = call_tool(&app, &key, "get_queue", json!({})).await;
    assert_eq!(queue["items"].as_array().map(Vec::len), Some(0));

    // Bookmarks.
    let bookmark = call_tool(
        &app,
        &key,
        "add_bookmark",
        json!({ "episode_id": ep_id, "position_seconds": 42, "note": "key point" }),
    )
    .await;
    assert_eq!(bookmark["bookmark"]["position_seconds"].as_i64(), Some(42));
    assert_eq!(bookmark["bookmark"]["note"].as_str(), Some("key point"));
    let bookmark_id = bookmark["bookmark"]["id"].as_u64().expect("bookmark id");
    let bookmarks = call_tool(&app, &key, "list_bookmarks", json!({ "episode_id": ep_id })).await;
    assert_eq!(bookmarks["bookmarks"].as_array().map(Vec::len), Some(1));
    let deleted_bookmark = call_tool(
        &app,
        &key,
        "delete_bookmark",
        json!({ "episode_id": ep_id, "bookmark_id": bookmark_id }),
    )
    .await;
    assert_eq!(deleted_bookmark["deleted"].as_bool(), Some(true));

    // Playlist and smart playlist mutations.
    let created_playlist = call_tool(&app, &key, "create_playlist", json!({ "name": "MCP Edit" })).await;
    let created_playlist_id = created_playlist["id"].as_u64().expect("created playlist id");
    let added_item = call_tool(
        &app,
        &key,
        "add_to_playlist",
        json!({ "playlist_id": created_playlist_id, "episode_id": ep_id }),
    )
    .await;
    assert_eq!(added_item["episode_id"].as_u64(), Some(ep_id));
    let removed_item = call_tool(
        &app,
        &key,
        "remove_from_playlist",
        json!({ "playlist_id": created_playlist_id, "episode_id": ep_id }),
    )
    .await;
    assert_eq!(removed_item["removed"].as_bool(), Some(true));
    let deleted_playlist = call_tool(
        &app,
        &key,
        "delete_playlist",
        json!({ "playlist_id": created_playlist_id }),
    )
    .await;
    assert_eq!(deleted_playlist["deleted"].as_bool(), Some(true));

    let smart = call_tool(
        &app,
        &key,
        "create_smart_playlist",
        json!({ "name": "MCP Smart", "filters": { "query": "one" } }),
    )
    .await;
    let smart_id = smart["id"].as_u64().expect("smart playlist id");
    let smart_enqueued = call_tool(
        &app,
        &key,
        "enqueue_smart_playlist",
        json!({ "smart_playlist_id": smart_id }),
    )
    .await;
    assert_eq!(smart_enqueued["enqueued"].as_u64(), Some(1));
    call_tool(&app, &key, "clear_queue", json!({})).await;

    // Playlists.
    let playlists = call_tool(&app, &key, "list_playlists", json!({})).await;
    assert_eq!(playlists[0]["name"].as_str(), Some("MCP Mix"));
    let detail = call_tool(&app, &key, "get_playlist", json!({ "playlist_id": playlist_id })).await;
    assert_eq!(detail["items"][0]["episode_id"].as_u64(), Some(ep_id));
    assert_eq!(detail["items"][0]["title"].as_str(), Some("MCP Episode One"));

    // Favorites and stats.
    let fav = call_tool(
        &app,
        &key,
        "toggle_favorite",
        json!({ "target": "episode", "id": ep_id, "favorite": true }),
    )
    .await;
    assert_eq!(fav["favorited"].as_bool(), Some(true));
    let stats = call_tool(&app, &key, "get_listening_stats", json!({})).await;
    assert!(stats.get("total_seconds").is_some(), "stats payload: {stats}");

    // Inbox archive/restore and play status.
    let archived = call_tool(&app, &key, "archive_inbox", json!({ "episode_ids": [ep_id] })).await;
    assert_eq!(archived["archived"].as_bool(), Some(true));
    let unarchived = call_tool(
        &app,
        &key,
        "archive_inbox",
        json!({ "episode_ids": [ep_id], "archived": false }),
    )
    .await;
    assert_eq!(unarchived["archived"].as_bool(), Some(false));
    let marked = call_tool(
        &app,
        &key,
        "mark_episode_played",
        json!({ "episode_id": ep_id, "completed": true }),
    )
    .await;
    assert_eq!(marked["completed"].as_bool(), Some(true));

    // Unsubscribe.
    let unsub = call_tool(&app, &key, "unsubscribe_podcast", json!({ "podcast_id": podcast_id })).await;
    assert_eq!(unsub["unsubscribed"].as_bool(), Some(true));
    let podcasts_after = call_tool(&app, &key, "list_podcasts", json!({})).await;
    assert_eq!(podcasts_after.as_array().map(Vec::len), Some(0));
}

async fn spawn_person_feed() -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback listener should bind");
    let addr = listener.local_addr().expect("listener should have local addr");

    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd" xmlns:podcast="https://podcastindex.org/namespace/1.0">
          <channel>
            <title>Mion Hosts Show</title>
            <podcast:person role="host" href="https://example.com/alice">Alice</podcast:person>
            <item>
              <guid>mcp-host-ep-1</guid>
              <title>Host Episode One</title>
              <itunes:duration>300</itunes:duration>
              <enclosure url="http://{addr}/ep1.mp3" length="10000" type="audio/mpeg" />
              <podcast:person role="guest" href="https://example.com/bob">Bob</podcast:person>
              <podcast:person role="guest" href="https://example.com/alice">Alice</podcast:person>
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

#[laravel::test(app = app_with_private_urls)]
async fn mcp_should_expose_and_follow_hosts(app: Application) {
    let feed_url = spawn_person_feed().await;
    let key = setup_admin(&app).await;

    let subscribed = call_tool(&app, &key, "subscribe_podcast", json!({ "rss_url": feed_url })).await;
    assert_eq!(subscribed["subscribed"].as_bool(), Some(true));

    let list = rpc(&app, &key, "tools/list", json!({})).await;
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    for expected in ["list_hosts", "list_host_suggestions", "follow_host", "unfollow_host"] {
        assert!(names.contains(&expected), "missing tool {expected} in {names:?}");
    }

    let podcasts = call_tool(&app, &key, "list_podcasts", json!({})).await;
    let podcast_id = podcasts[0]["id"].as_u64().expect("podcast id");
    let podcast_persons = podcasts[0]["persons"].as_array().expect("podcast persons");
    assert_eq!(podcast_persons.len(), 1);
    assert_eq!(podcast_persons[0]["name"].as_str(), Some("Alice"));

    let episodes = call_tool(&app, &key, "list_episodes", json!({ "podcast_id": podcast_id })).await;
    let episode_id = episodes[0]["id"].as_u64().expect("episode id");
    let episode = call_tool(&app, &key, "get_episode", json!({ "episode_id": episode_id })).await;
    let episode_persons = episode["persons"].as_array().expect("episode persons");
    assert_eq!(episode_persons.len(), 2);
    assert_eq!(episode_persons[0]["name"].as_str(), Some("Bob"));

    let hosts = call_tool(&app, &key, "list_hosts", json!({})).await;
    let hosts = hosts.as_array().expect("hosts array");
    assert_eq!(hosts.len(), 2);
    assert_eq!(hosts[0]["name"].as_str(), Some("Alice"));
    assert_eq!(hosts[0]["role"].as_str(), Some("host"));
    assert_eq!(
        hosts[0]["roles"].as_array().map(Vec::len),
        Some(2),
        "Alice should keep both host and guest roles"
    );
    assert_eq!(hosts[0]["followed"].as_bool(), Some(false));
    assert_eq!(hosts[0]["podcast_ids"][0].as_u64(), Some(podcast_id));
    assert_eq!(hosts[1]["name"].as_str(), Some("Bob"));
    assert_eq!(hosts[1]["role"].as_str(), Some("guest"));

    let guests = call_tool(&app, &key, "list_hosts", json!({ "role": "guest" })).await;
    let guest_names: Vec<&str> = guests
        .as_array()
        .expect("guest hosts")
        .iter()
        .filter_map(|host| host["name"].as_str())
        .collect();
    assert_eq!(guest_names, vec!["Alice", "Bob"]);
    let limited = call_tool(&app, &key, "list_hosts", json!({ "limit": 1 })).await;
    assert_eq!(limited.as_array().map(Vec::len), Some(1));
    let inaccessible = call_tool(&app, &key, "list_hosts", json!({ "podcast_id": 999999 })).await;
    assert!(inaccessible.as_array().expect("hosts array").is_empty());
    let filtered = call_tool(
        &app,
        &key,
        "list_hosts",
        json!({ "q": "ali", "podcast_id": podcast_id }),
    )
    .await;
    assert_eq!(filtered.as_array().map(Vec::len), Some(1));
    assert_eq!(filtered[0]["name"].as_str(), Some("Alice"));

    let suggestions = call_tool(&app, &key, "list_host_suggestions", json!({})).await;
    assert_eq!(suggestions.as_array().map(Vec::len), Some(2));

    let followed = call_tool(
        &app,
        &key,
        "follow_host",
        json!({ "name": "Alice", "role": "host", "href": "https://example.com/alice" }),
    )
    .await;
    assert_eq!(followed["followed"].as_bool(), Some(true));
    assert_eq!(followed["key"].as_str(), Some("href:https://example.com/alice"));
    let follow_id = followed["id"].as_u64().expect("follow id");

    let followed_hosts = call_tool(&app, &key, "list_hosts", json!({ "followed": true })).await;
    assert_eq!(followed_hosts.as_array().map(Vec::len), Some(1));
    assert_eq!(followed_hosts[0]["follow_id"].as_u64(), Some(follow_id));
    let unfollowed_hosts = call_tool(&app, &key, "list_hosts", json!({ "followed": false })).await;
    assert_eq!(unfollowed_hosts.as_array().map(Vec::len), Some(1));
    assert_eq!(unfollowed_hosts[0]["name"].as_str(), Some("Bob"));

    let suggestions_after = call_tool(&app, &key, "list_host_suggestions", json!({})).await;
    assert_eq!(suggestions_after.as_array().map(Vec::len), Some(1));
    assert_eq!(suggestions_after[0]["name"].as_str(), Some("Bob"));

    let unfollowed = call_tool(&app, &key, "unfollow_host", json!({ "id": follow_id })).await;
    assert_eq!(unfollowed["unfollowed"].as_bool(), Some(true));
    let suggestions_again = call_tool(&app, &key, "list_host_suggestions", json!({})).await;
    assert_eq!(suggestions_again.as_array().map(Vec::len), Some(2));

    // Re-follow: updating metadata keeps one follow, then unfollow by key and by name.
    let followed_again = call_tool(
        &app,
        &key,
        "follow_host",
        json!({ "name": "Alice", "role": "guest", "href": "https://example.com/alice" }),
    )
    .await;
    let follow_again_id = followed_again["id"].as_u64().expect("follow again id");
    assert_eq!(followed_again["followed"].as_bool(), Some(true));
    assert_eq!(followed_again["role"].as_str(), Some("guest"));
    let unfollowed_by_key = call_tool(
        &app,
        &key,
        "unfollow_host",
        json!({ "key": "href:https://example.com/alice" }),
    )
    .await;
    assert_eq!(unfollowed_by_key["id"].as_u64(), Some(follow_again_id));

    let followed_bob = call_tool(&app, &key, "follow_host", json!({ "name": "Bob" })).await;
    assert_eq!(followed_bob["followed"].as_bool(), Some(true));
    let unfollowed_by_name = call_tool(&app, &key, "unfollow_host", json!({ "name": "bob" })).await;
    assert_eq!(unfollowed_by_name["unfollowed"].as_bool(), Some(true));

    // Ambiguous name requires id or key; invalid URL is rejected.
    let _ = call_tool(
        &app,
        &key,
        "follow_host",
        json!({ "name": "Alice", "href": "https://example.com/alice" }),
    )
    .await;
    let followed_other_alice = call_tool(
        &app,
        &key,
        "follow_host",
        json!({ "name": "Alice", "href": "https://example.com/alice-2" }),
    )
    .await;
    let other_follow_id = followed_other_alice["id"].as_u64().expect("other follow id");
    let ambiguous = rpc(
        &app,
        &key,
        "tools/call",
        json!({ "name": "unfollow_host", "arguments": { "name": "Alice" } }),
    )
    .await;
    assert_eq!(ambiguous["result"]["isError"].as_bool(), Some(true));
    let _ = call_tool(&app, &key, "unfollow_host", json!({ "id": other_follow_id })).await;

    let invalid_url = rpc(
        &app,
        &key,
        "tools/call",
        json!({ "name": "follow_host", "arguments": { "name": "Mallory", "href": "javascript:alert(1)" } }),
    )
    .await;
    assert_eq!(invalid_url["result"]["isError"].as_bool(), Some(true));

    // refresh_podcast reports the handler's status payload and propagates errors.
    let refreshed = call_tool(
        &app,
        &key,
        "refresh_podcast",
        json!({ "podcast_id": podcast_id, "force": true }),
    )
    .await;
    assert_eq!(refreshed["refreshed"].as_bool(), Some(true));
    assert_eq!(refreshed["status"].as_str(), Some("updated"));
    assert_eq!(refreshed["force"].as_bool(), Some(true));
    let failed_refresh = rpc(
        &app,
        &key,
        "tools/call",
        json!({ "name": "refresh_podcast", "arguments": { "podcast_id": 999999 } }),
    )
    .await;
    assert_eq!(failed_refresh["result"]["isError"].as_bool(), Some(true));

    let missing = rpc(
        &app,
        &key,
        "tools/call",
        json!({ "name": "unfollow_host", "arguments": { "id": 999999 } }),
    )
    .await;
    assert_eq!(missing["result"]["isError"].as_bool(), Some(true));
}

#[laravel::test(app = app_with_private_urls)]
async fn mcp_should_return_tool_errors_and_reject_bad_jsonrpc(app: Application) {
    let key = setup_admin(&app).await;

    let missing = rpc(
        &app,
        &key,
        "tools/call",
        json!({ "name": "get_episode", "arguments": {} }),
    )
    .await;
    assert_eq!(missing["result"]["isError"].as_bool(), Some(true));

    let unknown = rpc(&app, &key, "tools/call", json!({ "name": "nope", "arguments": {} })).await;
    assert_eq!(unknown["result"]["isError"].as_bool(), Some(true));

    let bad_method = rpc(&app, &key, "bogus/method", json!({})).await;
    assert_eq!(bad_method["error"]["code"].as_i64(), Some(-32601));
}
