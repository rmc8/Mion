use std::path::Path;

use futures_util::StreamExt;
use tokio::fs;

use crate::config::mion::Mion;

use super::*;

async fn exercise_backend(storage: &MediaStorage) {
    let payload = b"0123456789";
    storage.put_bytes("covers/1.jpg", payload).await.unwrap();
    let head = storage.head("covers/1.jpg").await.unwrap().expect("object exists");
    assert_eq!(head.size, payload.len() as u64);
    assert!(head.etag.starts_with('"'));
    assert_eq!(
        storage.read_bytes("covers/1.jpg").await.unwrap().as_deref(),
        Some(payload.as_slice())
    );

    let mut stream = storage
        .stream_range("covers/1.jpg", 2, 5)
        .await
        .unwrap()
        .expect("range stream");
    let mut collected = Vec::new();
    while let Some(chunk) = stream.next().await {
        collected.extend_from_slice(&chunk.unwrap());
    }
    assert_eq!(collected, b"2345");

    storage.delete("covers/1.jpg").await.unwrap();
    assert!(storage.head("covers/1.jpg").await.unwrap().is_none());
    assert!(storage.delete("covers/1.jpg").await.is_ok());
}

#[tokio::test]
async fn in_memory_object_storage_should_support_lifecycle_and_ranges() {
    let storage = MediaStorage::in_memory("mion-media");
    exercise_backend(&storage).await;
    let content_type = storage.read_bytes("missing.jpg").await.unwrap();
    assert!(content_type.is_none());
}

#[tokio::test]
async fn object_storage_should_put_file_and_materialize() {
    let storage = MediaStorage::in_memory("prefix");
    let base = std::env::temp_dir().join(format!("mion-storage-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base).await;
    fs::create_dir_all(&base).await.unwrap();
    let source = base.join("source.bin");
    fs::write(&source, b"audio-bytes").await.unwrap();

    let size = storage.put_file("podcasts/1/ep-1.mp3", &source).await.unwrap();
    assert_eq!(size, 11);
    assert!(source.exists());

    let work = base.join("work");
    let materialized = storage
        .materialize_to_file("podcasts/1/ep-1.mp3", &work)
        .await
        .unwrap()
        .expect("materialized file");
    assert_eq!(fs::read(&materialized).await.unwrap(), b"audio-bytes");
    let _ = fs::remove_dir_all(&base).await;
}

#[tokio::test]
async fn local_storage_should_support_legacy_base_paths() {
    let root = std::env::temp_dir().join(format!("mion-local-storage-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root).await;
    let base = root.join("base");
    let media_root = base.join("storage/app/media");
    fs::create_dir_all(&media_root).await.unwrap();
    let legacy_dir = media_root.join("podcasts/1");
    fs::create_dir_all(&legacy_dir).await.unwrap();
    fs::write(legacy_dir.join("legacy.mp3"), b"legacy").await.unwrap();

    let storage = MediaStorage::Local {
        root: media_root.clone(),
        base_path: base.clone(),
    };
    let legacy = storage.head("storage/app/media/podcasts/1/legacy.mp3").await.unwrap();
    assert_eq!(legacy.map(|info| info.size), Some(6));
    let relative = storage.head("podcasts/1/legacy.mp3").await.unwrap();
    assert_eq!(relative.map(|info| info.size), Some(6));
    assert!(storage.local_path("../outside.mp3").is_none());
    assert!(storage.local_path("/etc/passwd").is_none());
    assert!(storage.local_path("podcasts/1/legacy.mp3").is_some());
    let _ = fs::remove_dir_all(&root).await;
}

#[test]
fn from_config_should_reject_missing_bucket_for_s3() {
    let config = Mion {
        data_dir: "data".into(),
        media_dir: "media".into(),
        static_dir: "static".into(),
        poll_interval_seconds: 3600,
        max_parallel_downloads: 2,
        media_proxy_enabled: true,
        media_proxy_referer: String::new(),
        media_proxy_timeout_seconds: 30,
        audio_transcode_enabled: false,
        ffmpeg_binary: "ffmpeg".to_string(),
        audio_transcode_cache_enabled: true,
        audio_cut_enabled: false,
        ytdlp_enabled: false,
        ytdlp_binary: "yt-dlp".to_string(),
        ytdlp_cookies_file: String::new(),
        ytdlp_audio_quality: "5".to_string(),
        ytdlp_extra_args: String::new(),
        ytdlp_redownload_days: 0,
        ytdlp_retry_max: 2,
        cookie_secure: false,
        allow_private_urls: false,
        oidc_enabled: false,
        oidc_provider_name: String::new(),
        oidc_issuer_url: String::new(),
        oidc_client_id: String::new(),
        oidc_client_secret: String::new(),
        oidc_redirect_uri: String::new(),
        oidc_scopes: String::new(),
        oidc_auto_register: false,
        sponsorblock_enabled: true,
        sponsorblock_api_url: String::new(),
        sponsorblock_categories: String::new(),
        podcastindex_key: String::new(),
        podcastindex_secret: String::new(),
        podcastindex_api_url: String::new(),
        itunes_api_url: String::new(),
        vector_backend: "sqlite".to_string(),
        qdrant_url: String::new(),
        qdrant_api_key: String::new(),
        qdrant_collection: String::new(),
        media_disk: "s3".into(),
        s3_endpoint: String::new(),
        s3_bucket: String::new(),
        s3_region: String::new(),
        s3_access_key_id: String::new(),
        s3_secret_access_key: String::new(),
        s3_prefix: String::new(),
        s3_allow_http: false,
        s3_virtual_hosted_style: false,
        proxy_auth_enabled: false,
        proxy_auth_header: "x-forwarded-user".to_string(),
    };
    let error = MediaStorage::from_config(&config, Path::new("/tmp")).err().unwrap();
    assert!(error.to_string().contains("S3_BUCKET"));
}
