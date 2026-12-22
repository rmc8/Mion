use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use laravel::auth::Authenticate;
use laravel::container::Container;
use laravel::foundation::{ApplicationBuilder, ServiceProvider};
use laravel::{Application, model};

use crate::config::mion::Mion;
use crate::http::guards::ApiKeyGuard;
use crate::http::handlers::{audiobookshelf, gpodder, health, media};
use crate::http::middleware::example_middleware;
use crate::models::User;
use crate::routes;
use crate::services::scheduler;
use crate::support::media_storage::MediaStorage;
use crate::support::storage;

laravel::db::migrations!(fn migrations = "database/migrations");

static SCHEDULER_STARTED: AtomicBool = AtomicBool::new(false);

fn should_start_background_scheduler() -> bool {
    if cfg!(test) {
        return false;
    }
    let first_arg = std::env::args().nth(1);
    matches!(first_arg.as_deref(), None | Some("serve"))
}

struct RuntimeDirsProvider;

impl ServiceProvider for RuntimeDirsProvider {
    async fn boot(&self, _app: &Container) -> laravel::Result<()> {
        let config = laravel::config();
        let mion = config.section::<Mion>();
        let base_path = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
        storage::ensure_runtime_dirs(mion, &base_path)?;
        MediaStorage::from_config(mion, &base_path)?;

        if std::env::var("APP_KEY").map(|v| v.trim().is_empty()).unwrap_or(true) {
            tracing::warn!(
                "APP_KEY is not set; encrypted cookies and sessions will fail with 500. Set APP_KEY=base64:<32 random bytes>."
            );
        }

        if should_start_background_scheduler() && !SCHEDULER_STARTED.swap(true, Ordering::SeqCst) {
            let interval_secs = mion.poll_interval_seconds.max(60);
            let mion_clone = mion.clone();
            tokio::spawn(async move {
                let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
                // Skip the immediate first tick so HTTP startup stays instant.
                ticker.tick().await;
                tracing::info!(interval_secs, "built-in maintenance scheduler started");
                loop {
                    ticker.tick().await;
                    match scheduler::run_maintenance_cycle(&mion_clone).await {
                        Ok(report) => {
                            tracing::info!(
                                refreshed = report.refreshed,
                                added_episodes = report.added_episodes,
                                downloaded = report.downloaded,
                                cleaned_up = report.cleaned_up,
                                backed_up = report.backed_up,
                                errors = report.errors,
                                "scheduled maintenance completed"
                            );
                        }
                        Err(err) => {
                            tracing::warn!(error = %err, "scheduled maintenance failed");
                        }
                    }
                }
            });
        }

        Ok(())
    }
}

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_providers(|providers| {
            providers.add(RuntimeDirsProvider);
        })
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .api_prefix("/api/v1")
                .channels(routes::channels::routes)
                .routes(|route| {
                    // Minimal Audiobookshelf-compatible API (mounted under /abs for clients).
                    route.get("/abs/api/status", audiobookshelf::status);
                    route.post("/abs/api/login", audiobookshelf::login);
                    route.get("/abs/api/me", audiobookshelf::me);
                    route.get("/abs/api/libraries", audiobookshelf::libraries);
                    route.get("/abs/api/libraries/{id}", audiobookshelf::library);
                    route.get("/abs/api/libraries/{id}/items", audiobookshelf::library_items);
                    route.get("/abs/api/libraries/{id}/authors", audiobookshelf::library_authors);
                    route.get("/abs/api/libraries/{id}/series", audiobookshelf::library_series);
                    route.get("/abs/api/libraries/{id}/search", audiobookshelf::library_search);
                    route.get("/abs/api/items/{id}", audiobookshelf::item);
                    route.get("/abs/api/items/{id}/cover", audiobookshelf::item_cover);
                    route.get("/abs/api/items/{id}/download", audiobookshelf::item_stream);
                    route.get("/abs/api/items/{id}/play", audiobookshelf::item_stream);
                    route.get("/abs/api/me/progress/{id}", audiobookshelf::get_progress);
                    route.patch("/abs/api/me/progress/{id}", audiobookshelf::update_progress);
                    route.get("/abs/api/me/bookmarks", audiobookshelf::bookmarks);
                    route.post("/abs/api/me/bookmarks", audiobookshelf::create_bookmark);
                    route.patch("/abs/api/me/bookmarks/{id}", audiobookshelf::update_bookmark);
                    route.delete("/abs/api/me/bookmarks/{id}", audiobookshelf::delete_bookmark);
                    route.get("/abs/api/collections", audiobookshelf::collections);
                    route.post("/abs/api/collections", audiobookshelf::create_collection);
                    route.get("/abs/api/collections/{id}", audiobookshelf::collection);
                    route.patch("/abs/api/collections/{id}", audiobookshelf::update_collection);
                    route.delete("/abs/api/collections/{id}", audiobookshelf::delete_collection);
                    route.post("/abs/api/collections/{id}/book", audiobookshelf::collection_add_book);
                    route.delete("/abs/api/collections/{id}/book", audiobookshelf::collection_remove_book);
                    route.post("/abs/api/upload", crate::http::handlers::local::upload);
                    route.get("/up", health::show);
                    route.middleware(Authenticate::via::<ApiKeyGuard>()).group(|route| {
                        route.get("/media/episodes/{id}", media::stream_episode);
                    });
                    // gPodder API v2 (AntennaPod / Kasts sync)
                    route.post("/api/2/auth/{username}/login.json", gpodder::login);
                    route.post("/api/2/auth/{username}/logout.json", gpodder::logout);
                    route.get("/api/2/devices/{username}", gpodder::get_devices);
                    route.post("/api/2/devices/{username}/{device}", gpodder::post_device);
                    route.patch("/api/2/devices/{username}/{device}", gpodder::patch_device);
                    route.get("/api/2/subscriptions/{username}/{device}", gpodder::get_subscriptions);
                    route.post("/api/2/subscriptions/{username}/{device}", gpodder::post_subscriptions);
                    route.get("/api/2/episodes/{username}", gpodder::get_episode_actions);
                    route.post("/api/2/episodes/{username}", gpodder::post_episode_actions);
                });
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(example_middleware);
            });
        })
}

pub fn create() -> Application {
    configure().create()
}
