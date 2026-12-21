mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use laravel::testing::prelude::*;

static MOCK: OnceLock<(String, Arc<common::MockState>)> = OnceLock::new();
static NEXT_TEST: AtomicUsize = AtomicUsize::new(0);

fn mock_services() -> &'static (String, Arc<common::MockState>) {
    MOCK.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("mock runtime");
            runtime.block_on(async move {
                let services = common::spawn_mock_services().await;
                let _ = tx.send((services.origin, services.state));
                std::future::pending::<()>().await;
            });
        });
        rx.recv_timeout(std::time::Duration::from_secs(10))
            .expect("mock services should start")
    })
}

fn app_with_qdrant() -> Application {
    let (origin, _) = mock_services();
    let id = NEXT_TEST.fetch_add(1, Ordering::SeqCst);
    let data_dir = std::env::temp_dir().join(format!("mion-semantic-qdrant-{}-{id}", std::process::id()));
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("VECTOR_BACKEND", "qdrant")
        .with_env("QDRANT_URL", format!("{origin}/qdrant"))
        .with_env("QDRANT_COLLECTION", "testcol")
        .with_env("DATA_DIR", data_dir.to_string_lossy().to_string())
        .with_env("MEDIA_DIR", data_dir.join("media").to_string_lossy().to_string())
        .create()
}

#[laravel::test(app = app_with_qdrant)]
async fn qdrant_backend_should_index_and_search_transcripts(app: Application) {
    let (origin, state) = mock_services();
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
        .json(json!({ "rss_url": format!("{origin}/feed.xml") }))
        .await;
    created.assert_status(201);
    let podcast_id = created.json()["id"].as_u64().expect("podcast id");

    app.patch("/api/v1/settings/server")
        .header("X-API-Key", &key)
        .json(json!({
            "embedding_provider": "openai_compatible",
            "embedding_api_key": "test-key",
            "embedding_base_url": format!("{origin}/v1"),
            "embedding_model": "test-embed"
        }))
        .await
        .assert_ok();

    let episodes = app
        .get(format!("/api/v1/episodes?podcast_id={podcast_id}"))
        .header("X-API-Key", &key)
        .await;
    episodes.assert_ok();
    let episodes_body = episodes.json();
    let episode_list = episodes_body.as_array().expect("episodes");
    let rust_episode = episode_list
        .iter()
        .find(|item| item["title"].as_str() == Some("Rust Ownership Episode"))
        .and_then(|item| item["id"].as_u64())
        .expect("rust episode id");

    for item in episode_list {
        let episode_id = item["id"].as_u64().expect("episode id");
        app.get(format!("/api/v1/episodes/{episode_id}/transcript"))
            .header("X-API-Key", &key)
            .await
            .assert_ok();
    }

    assert!(state.qdrant_points() >= 2, "chunks should be upserted into Qdrant");
    let status = app.get("/api/v1/semantic/status").header("X-API-Key", &key).await;
    status.assert_ok();
    assert_eq!(status.json()["vector_backend"].as_str(), Some("qdrant"));
    assert!(status.json()["chunk_count"].as_u64().unwrap_or_default() >= 2);

    let search = app
        .get("/api/v1/semantic/search?q=ownership%20borrowing&mode=semantic")
        .header("X-API-Key", &key)
        .await;
    search.assert_ok();
    let body = search.json();
    assert_eq!(body["mode_used"].as_str(), Some("semantic"));
    assert_eq!(body["semantic_available"].as_bool(), Some(true));
    let results = body["results"].as_array().expect("results");
    assert!(!results.is_empty());
    assert_eq!(results[0]["episode_id"].as_u64(), Some(rust_episode));
    assert_eq!(results[0]["source"].as_str(), Some("semantic"));

    // Reindex clears and repopulates Qdrant.
    let reindex = app.post("/api/v1/semantic/reindex").header("X-API-Key", &key).await;
    reindex.assert_ok();
    assert_eq!(reindex.json()["failed"].as_u64(), Some(0));
    assert!(state.qdrant_points() >= 2);
}
