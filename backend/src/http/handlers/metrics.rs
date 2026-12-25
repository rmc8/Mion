use laravel::config::Section;
use laravel::http::{StatusCode, header};
use laravel::prelude::*;
use serde_json::{Value, json};
use tokio::fs;

use crate::config::mion::Mion;
use crate::http::handlers::server_settings::load_settings;
use crate::models::{Episode, EpisodeFile, Podcast, PushSubscription, User};
use crate::services::backup;
use crate::support::api_error::ApiError;
use crate::support::secret_box;

/// `GET /metrics` — Prometheus exposition format metrics for Mion.
pub async fn prometheus() -> Response {
    let db_ok = laravel::db::query!("SELECT 1").scalar::<i64>().await.is_ok();
    let (podcasts_total, podcasts_failing, youtube_total, youtube_failing) = match Podcast::query().get().await {
        Ok(list) => {
            let total = list.len();
            let failing = list.iter().filter(|p| p.consecutive_failures > 0).count();
            let yt_total = list
                .iter()
                .filter(|p| p.rss_url.contains("youtube.com") || p.rss_url.contains("youtu.be"))
                .count();
            let yt_failing = list
                .iter()
                .filter(|p| {
                    (p.rss_url.contains("youtube.com") || p.rss_url.contains("youtu.be")) && p.consecutive_failures > 0
                })
                .count();
            (total, failing, yt_total, yt_failing)
        }
        Err(_) => (0, 0, 0, 0),
    };
    let episodes_total = Episode::query().get().await.map_or(0, |v| v.len());
    let users_total = User::query().get().await.map_or(0, |v| v.len());
    let (downloaded_files, media_bytes) = EpisodeFile::query()
        .filter(EpisodeFile::deleted_at.is_null())
        .get()
        .await
        .map_or((0, 0i64), |files| {
            let bytes: i64 = files.iter().map(|f| f.file_size_bytes).sum();
            (files.len(), bytes)
        });
    let db_bytes = match backup::sqlite_database_path().await {
        Some(path) => fs::metadata(path).await.map_or(0, |m| m.len()),
        None => 0,
    };

    let body = format!(
        "\
# HELP mion_up Whether the Mion database health check succeeded (1 = up, 0 = down).
# TYPE mion_up gauge
mion_up {}
# HELP mion_build_info Build metadata for Mion.
# TYPE mion_build_info gauge
mion_build_info{{version=\"{}\",arch=\"{}\",os=\"{}\"}} 1
# HELP mion_podcasts_total Total number of podcasts in the library.
# TYPE mion_podcasts_total gauge
mion_podcasts_total {podcasts_total}
# HELP mion_podcasts_failing Number of podcasts with consecutive feed refresh failures.
# TYPE mion_podcasts_failing gauge
mion_podcasts_failing {podcasts_failing}
# HELP mion_source_podcasts_total Podcasts grouped by source type.
# TYPE mion_source_podcasts_total gauge
mion_source_podcasts_total{{source=\"rss\"}} {}
mion_source_podcasts_total{{source=\"youtube\"}} {youtube_total}
# HELP mion_source_podcasts_failing Failing podcasts grouped by source type.
# TYPE mion_source_podcasts_failing gauge
mion_source_podcasts_failing{{source=\"rss\"}} {}
mion_source_podcasts_failing{{source=\"youtube\"}} {youtube_failing}
# HELP mion_episodes_total Total number of episodes in the library.
# TYPE mion_episodes_total gauge
mion_episodes_total {episodes_total}
# HELP mion_downloaded_files_total Active downloaded episode media files.
# TYPE mion_downloaded_files_total gauge
mion_downloaded_files_total {downloaded_files}
# HELP mion_media_bytes_total Total size in bytes of active downloaded media files.
# TYPE mion_media_bytes_total gauge
mion_media_bytes_total {media_bytes}
# HELP mion_users_total Total number of user accounts.
# TYPE mion_users_total gauge
mion_users_total {users_total}
# HELP mion_db_bytes SQLite database file size in bytes.
# TYPE mion_db_bytes gauge
mion_db_bytes {db_bytes}
",
        i32::from(db_ok),
        env!("CARGO_PKG_VERSION"),
        std::env::consts::ARCH,
        std::env::consts::OS,
        podcasts_total.saturating_sub(youtube_total),
        podcasts_failing.saturating_sub(youtube_failing),
    );

    (
        if db_ok {
            StatusCode::OK
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        },
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8".to_string(),
        )],
        body,
    )
        .into_response()
}

/// `GET /api/v1/system/features` — admin feature & source status overview.
///
/// Returns HTTP 503 when the database check fails or a configured source has an active outage.
pub async fn features(Authenticated(user): Authenticated<User>, mion: Section<Mion>) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }

    let db_ok = laravel::db::query!("SELECT 1").scalar::<i64>().await.is_ok();
    let settings = load_settings(&mion).await;
    let podcasts = Podcast::query().get().await.unwrap_or_default();
    let push_subs = PushSubscription::query().get().await.map_or(0, |v| v.len());

    let rss_total = podcasts
        .iter()
        .filter(|p| !p.is_local && !p.rss_url.contains("youtube.com") && !p.rss_url.contains("youtu.be"))
        .count();
    let rss_failing = podcasts
        .iter()
        .filter(|p| {
            !p.is_local
                && !p.rss_url.contains("youtube.com")
                && !p.rss_url.contains("youtu.be")
                && p.consecutive_failures > 0
        })
        .count();
    let yt_total = podcasts
        .iter()
        .filter(|p| p.rss_url.contains("youtube.com") || p.rss_url.contains("youtu.be"))
        .count();
    let yt_failing = podcasts
        .iter()
        .filter(|p| (p.rss_url.contains("youtube.com") || p.rss_url.contains("youtu.be")) && p.consecutive_failures > 0)
        .count();

    let app_key_set = secret_box::app_key().is_some();
    let transcription_on = !settings.transcription_provider.trim().is_empty();
    let embeddings_on = !settings.embedding_provider.trim().is_empty();
    let rag_on = !settings.rag_provider.trim().is_empty() || embeddings_on;
    let webhook_on = settings.webhook_enabled && !settings.webhook_url.trim().is_empty();
    let oidc_on =
        mion.oidc_enabled && !mion.oidc_issuer_url.trim().is_empty() && !mion.oidc_client_id.trim().is_empty();
    let podcast_index_on = !mion.podcastindex_key.trim().is_empty() && !mion.podcastindex_secret.trim().is_empty();
    let push_on = !settings.vapid_private_key.trim().is_empty();
    let smtp_on = crate::services::smtp::SmtpConfig::from_settings(&settings).is_some();
    let passkey_count = crate::models::PasskeyCredential::query()
        .get()
        .await
        .map_or(0, |v| v.len());

    let source_status = |total: usize, failing: usize| -> &'static str {
        if total == 0 {
            "off"
        } else if failing > 0 {
            "error"
        } else {
            "on"
        }
    };

    let features: Vec<Value> = vec![
        json!({
            "key": "database",
            "label": "Database",
            "status": if db_ok { "on" } else { "error" },
            "dependencies": ["DATABASE_URL"],
            "detail": if db_ok { "Connected" } else { "Health check failed" },
        }),
        json!({
            "key": "app_key",
            "label": "Secret Encryption (APP_KEY)",
            "status": if app_key_set { "on" } else { "error" },
            "dependencies": ["APP_KEY"],
            "detail": if app_key_set { "Enabled" } else { "APP_KEY not set; secrets cannot be encrypted" },
        }),
        json!({
            "key": "rss_sync",
            "label": "RSS Feed Sync",
            "status": source_status(rss_total, rss_failing),
            "dependencies": ["POLL_INTERVAL_SECONDS"],
            "detail": format!("{rss_total} feeds ({rss_failing} failing)"),
        }),
        json!({
            "key": "transcription",
            "label": "Transcription",
            "status": if transcription_on { "on" } else { "off" },
            "dependencies": ["transcription_provider"],
            "detail": if transcription_on { settings.transcription_provider.clone() } else { "Not configured".to_string() },
            "test_endpoint": "/api/v1/settings/transcription/test",
        }),
        json!({
            "key": "embeddings",
            "label": "Semantic Embeddings",
            "status": if embeddings_on { "on" } else { "off" },
            "dependencies": ["embedding_provider", "VECTOR_BACKEND"],
            "detail": if embeddings_on { format!("{} ({})", settings.embedding_provider, mion.vector_backend) } else { "Not configured".to_string() },
            "test_endpoint": "/api/v1/settings/embedding/test",
        }),
        json!({
            "key": "rag",
            "label": "Library Q&A (RAG)",
            "status": if rag_on { "on" } else { "off" },
            "dependencies": ["rag_provider", "embedding_provider"],
            "detail": if !settings.rag_provider.trim().is_empty() { settings.rag_provider.clone() } else if embeddings_on { "Reuses embedding provider".to_string() } else { "Not configured".to_string() },
        }),
        json!({
            "key": "webhook",
            "label": "Webhook Notifications",
            "status": if webhook_on { "on" } else { "off" },
            "dependencies": ["webhook_url"],
            "detail": if webhook_on { format!("{} events", settings.webhook_events.len()) } else { "Disabled".to_string() },
            "test_endpoint": "/api/v1/settings/webhook/test",
        }),
        json!({
            "key": "web_push",
            "label": "Web Push",
            "status": if push_on { "on" } else { "off" },
            "dependencies": ["vapid_private_key"],
            "detail": format!("{push_subs} active subscriptions"),
        }),
        json!({
            "key": "smtp",
            "label": "SMTP Email",
            "status": if smtp_on { "on" } else { "off" },
            "dependencies": ["smtp_enabled", "smtp_host", "smtp_from"],
            "detail": if smtp_on { settings.smtp_host.clone() } else { "Disabled".to_string() },
            "test_endpoint": "/api/v1/settings/smtp/test",
        }),
        json!({
            "key": "passkeys",
            "label": "Passkeys (WebAuthn)",
            "status": if passkey_count > 0 { "on" } else { "off" },
            "dependencies": ["APP_KEY", "HTTPS / localhost"],
            "detail": format!("{passkey_count} registered credentials"),
        }),
        json!({
            "key": "oidc",
            "label": "OIDC / SSO",
            "status": if oidc_on { "on" } else { "off" },
            "dependencies": ["OIDC_ENABLED", "OIDC_ISSUER_URL", "OIDC_CLIENT_ID"],
            "detail": if oidc_on { mion.oidc_provider_name.clone() } else { "Disabled".to_string() },
        }),
        json!({
            "key": "podcast_index",
            "label": "Podcast Index",
            "status": if podcast_index_on { "on" } else { "off" },
            "dependencies": ["PODCASTINDEX_KEY", "PODCASTINDEX_SECRET"],
            "detail": if podcast_index_on { "Configured".to_string() } else { "Not configured".to_string() },
        }),
        json!({
            "key": "sponsorblock",
            "label": "SponsorBlock",
            "status": if mion.sponsorblock_enabled { "on" } else { "off" },
            "dependencies": ["SPONSORBLOCK_ENABLED"],
            "detail": if mion.sponsorblock_enabled { mion.sponsorblock_categories.clone() } else { "Disabled".to_string() },
        }),
    ];

    let sources = vec![
        json!({
            "source": "rss",
            "total": rss_total,
            "failing": rss_failing,
            "status": source_status(rss_total, rss_failing),
        }),
        json!({
            "source": "youtube",
            "total": yt_total,
            "failing": yt_failing,
            "status": source_status(yt_total, yt_failing),
        }),
    ];

    let degraded = rss_failing > 0 || yt_failing > 0;
    let overall_status = if !db_ok {
        "error"
    } else if degraded || !app_key_set {
        "degraded"
    } else {
        "ok"
    };
    let http_status = if !db_ok {
        StatusCode::SERVICE_UNAVAILABLE
    } else {
        StatusCode::OK
    };

    Ok((
        http_status,
        Json(json!({
            "status": overall_status,
            "version": env!("CARGO_PKG_VERSION"),
            "features": features,
            "sources": sources,
        })),
    )
        .into_response())
}
