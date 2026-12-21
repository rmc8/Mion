mod common;

use std::sync::atomic::{AtomicUsize, Ordering};

use laravel::testing::prelude::*;

fn app_with_private_urls() -> Application {
    static NEXT_TEST: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_TEST.fetch_add(1, Ordering::SeqCst);
    let data_dir = std::env::temp_dir().join(format!("mion-semantic-test-{}-{id}", std::process::id()));
    app::testing::configure()
        .with_env("ALLOW_PRIVATE_URLS", "true")
        .with_env("VECTOR_BACKEND", "sqlite")
        .with_env("DATA_DIR", data_dir.to_string_lossy().to_string())
        .with_env("MEDIA_DIR", data_dir.join("media").to_string_lossy().to_string())
        .create()
}

async fn setup_admin(app: &Application) -> String {
    let setup = app
        .post("/api/v1/setup")
        .json(json!({
            "name": "Admin",
            "email": "admin@example.com",
            "password": "StrongPassword123!"
        }))
        .await;
    setup.assert_status(201);
    setup.json()["plaintext_key"].as_str().expect("key").to_string()
}

#[laravel::test(app = app_with_private_urls)]
async fn semantic_search_and_rag_should_index_transcripts_and_fall_back(app: Application) {
    let mock = common::spawn_mock_services().await;
    let key = setup_admin(&app).await;

    let created = app
        .post("/api/v1/podcasts")
        .header("X-API-Key", &key)
        .json(json!({ "rss_url": format!("{}/feed.xml", mock.origin) }))
        .await;
    created.assert_status(201);
    let podcast_id = created.json()["id"].as_u64().expect("podcast id");

    let episodes = app
        .get(format!("/api/v1/episodes?podcast_id={podcast_id}"))
        .header("X-API-Key", &key)
        .await;
    episodes.assert_ok();
    let list = episodes.json();
    let list = list.as_array().expect("episodes array");
    let rust_episode = list
        .iter()
        .find(|item| item["title"].as_str() == Some("Rust Ownership Episode"))
        .and_then(|item| item["id"].as_u64())
        .expect("rust episode");
    let coffee_episode = list
        .iter()
        .find(|item| item["title"].as_str() == Some("Coffee Brewing Episode"))
        .and_then(|item| item["id"].as_u64())
        .expect("coffee episode");

    let settings = app
        .patch("/api/v1/settings/server")
        .header("X-API-Key", &key)
        .json(json!({
            "embedding_provider": "openai_compatible",
            "embedding_api_key": "test-key",
            "embedding_base_url": format!("{}/v1", mock.origin),
            "embedding_model": "test-embed",
            "rag_provider": "openai_compatible",
            "rag_model": "test-chat"
        }))
        .await;
    settings.assert_ok();
    assert_eq!(settings.json()["embedding_api_key"].as_str(), Some(""));
    assert_eq!(settings.json()["embedding_api_key_set"].as_bool(), Some(true));

    let test_embedding = app
        .post("/api/v1/settings/embedding/test")
        .header("X-API-Key", &key)
        .await;
    test_embedding.assert_ok();
    assert_eq!(test_embedding.json()["ok"].as_bool(), Some(true));
    assert_eq!(test_embedding.json()["dimension"].as_u64(), Some(4));

    // Fetching transcripts indexes their chunks.
    for episode_id in [rust_episode, coffee_episode] {
        let transcript = app
            .get(format!("/api/v1/episodes/{episode_id}/transcript"))
            .header("X-API-Key", &key)
            .await;
        transcript.assert_ok();
        assert!(transcript.json()["transcript"]["content"].is_string());
    }

    let status = app.get("/api/v1/semantic/status").header("X-API-Key", &key).await;
    status.assert_ok();
    let status_json = status.json();
    assert_eq!(status_json["embedding_configured"].as_bool(), Some(true));
    assert_eq!(status_json["rag_configured"].as_bool(), Some(true));
    assert!(status_json["chunk_count"].as_u64().unwrap_or_default() >= 2);
    assert_eq!(status_json["indexed_episodes"].as_u64(), Some(2));
    assert_eq!(status_json["needs_reindex"].as_bool(), Some(false));

    let semantic = app
        .get("/api/v1/semantic/search?q=ownership%20and%20borrowing&mode=semantic")
        .header("X-API-Key", &key)
        .await;
    semantic.assert_ok();
    let body = semantic.json();
    assert_eq!(body["mode_used"].as_str(), Some("semantic"));
    assert_eq!(body["semantic_available"].as_bool(), Some(true));
    let results = body["results"].as_array().expect("semantic results");
    assert!(!results.is_empty());
    assert_eq!(results[0]["episode_id"].as_u64(), Some(rust_episode));
    assert!(results[0]["start_time"].as_f64().is_some());
    assert!(
        results[0]["snippet"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase()
            .contains("ownership")
    );
    assert_eq!(results[0]["source"].as_str(), Some("semantic"));
    let semantic_ids: Vec<u64> = results.iter().filter_map(|item| item["episode_id"].as_u64()).collect();
    let mut unique_semantic_ids = semantic_ids.clone();
    unique_semantic_ids.sort_unstable();
    unique_semantic_ids.dedup();
    assert_eq!(semantic_ids.len(), unique_semantic_ids.len());

    let coffee = app
        .get("/api/v1/semantic/search?q=pour%20over%20brewing&mode=semantic")
        .header("X-API-Key", &key)
        .await;
    coffee.assert_ok();
    assert_eq!(coffee.json()["results"][0]["episode_id"].as_u64(), Some(coffee_episode));

    let hybrid = app
        .get("/api/v1/semantic/search?q=ownership&mode=hybrid")
        .header("X-API-Key", &key)
        .await;
    hybrid.assert_ok();
    assert_eq!(hybrid.json()["mode_used"].as_str(), Some("hybrid"));
    let hybrid_body = hybrid.json();
    assert_eq!(hybrid_body["results"][0]["episode_id"].as_u64(), Some(rust_episode));
    let hybrid_ids: Vec<u64> = hybrid_body["results"]
        .as_array()
        .expect("hybrid results")
        .iter()
        .filter_map(|item| item["episode_id"].as_u64())
        .collect();
    let mut unique_hybrid_ids = hybrid_ids.clone();
    unique_hybrid_ids.sort_unstable();
    unique_hybrid_ids.dedup();
    assert_eq!(hybrid_ids.len(), unique_hybrid_ids.len());
    assert!(hybrid_body["total"].as_u64().unwrap_or_default() >= hybrid_ids.len() as u64);

    let keyword = app
        .get("/api/v1/semantic/search?q=ownership&mode=keyword")
        .header("X-API-Key", &key)
        .await;
    keyword.assert_ok();
    assert_eq!(keyword.json()["mode_used"].as_str(), Some("keyword"));

    // RAG returns an answer with timestamped citations.
    let ask = app
        .post("/api/v1/semantic/ask")
        .header("X-API-Key", &key)
        .json(json!({ "question": "How does Rust ownership work?" }))
        .await;
    ask.assert_ok();
    let ask_body = ask.json();
    assert!(ask_body["answer"].as_str().unwrap_or_default().contains("[1]"));
    let citations = ask_body["citations"].as_array().expect("citations");
    assert!(!citations.is_empty());
    assert_eq!(citations[0]["episode_id"].as_u64(), Some(rust_episode));
    assert!(citations[0]["start_time"].as_f64().is_some());
    assert!(mock.state.chat_calls.load(Ordering::SeqCst) >= 1);

    // Embedding outage falls back to keyword search with a warning.
    mock.state.fail_embeddings.store(true, Ordering::SeqCst);
    let fallback = app
        .get("/api/v1/semantic/search?q=ownership&mode=hybrid")
        .header("X-API-Key", &key)
        .await;
    fallback.assert_ok();
    let fallback_body = fallback.json();
    assert_eq!(fallback_body["mode_used"].as_str(), Some("keyword"));
    assert_eq!(fallback_body["semantic_available"].as_bool(), Some(false));
    assert!(fallback_body["warning"].is_string());
    assert!(!fallback_body["results"].as_array().map(Vec::is_empty).unwrap_or(true));

    let semantic_fallback = app
        .get("/api/v1/semantic/search?q=ownership&mode=semantic")
        .header("X-API-Key", &key)
        .await;
    semantic_fallback.assert_ok();
    assert_eq!(semantic_fallback.json()["mode_used"].as_str(), Some("keyword"));
    mock.state.fail_embeddings.store(false, Ordering::SeqCst);

    // Changing the embedding model marks chunks stale until reindexed.
    app.patch("/api/v1/settings/server")
        .header("X-API-Key", &key)
        .json(json!({ "embedding_model": "test-embed-v2" }))
        .await
        .assert_ok();
    let stale = app.get("/api/v1/semantic/status").header("X-API-Key", &key).await;
    stale.assert_ok();
    assert_eq!(stale.json()["needs_reindex"].as_bool(), Some(true));
    assert!(stale.json()["stale_chunks"].as_u64().unwrap_or_default() >= 1);

    let reindex = app.post("/api/v1/semantic/reindex").header("X-API-Key", &key).await;
    reindex.assert_ok();
    assert_eq!(reindex.json()["failed"].as_u64(), Some(0));
    assert!(reindex.json()["indexed_chunks"].as_u64().unwrap_or_default() >= 2);

    let fresh = app.get("/api/v1/semantic/status").header("X-API-Key", &key).await;
    fresh.assert_ok();
    assert_eq!(fresh.json()["needs_reindex"].as_bool(), Some(false));
}

#[laravel::test(app = app_with_private_urls)]
async fn semantic_and_rag_endpoints_validate_inputs_and_permissions(app: Application) {
    let key = setup_admin(&app).await;

    app.get("/api/v1/semantic/search?q=%20")
        .header("X-API-Key", &key)
        .await
        .assert_status(400);
    app.post("/api/v1/semantic/ask")
        .header("X-API-Key", &key)
        .json(json!({ "question": "" }))
        .await
        .assert_status(422);

    // RAG is not configured by default.
    let not_configured = app
        .post("/api/v1/semantic/ask")
        .header("X-API-Key", &key)
        .json(json!({ "question": "What happened?" }))
        .await;
    not_configured.assert_status(400);
    assert_eq!(not_configured.json()["error_code"].as_str(), Some("RAG_NOT_CONFIGURED"));

    // Reindex requires admin.
    let user_key = {
        use app::models::{ApiKey, User};
        use app::support::auth::{API_KEY_PREFIX, generate_token};
        use laravel::model::create;
        let user = User::factory().create().await.expect("user");
        let token = generate_token(API_KEY_PREFIX);
        create!(ApiKey {
            user_id: user.id,
            name: "Regular",
            key_prefix: &token.prefix,
            key_hash: &token.hash,
        })
        .await
        .expect("key");
        token.plaintext
    };
    app.post("/api/v1/semantic/reindex")
        .header("X-API-Key", &user_key)
        .await
        .assert_status(403);
}
