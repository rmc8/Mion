use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use laravel::auth::Authenticate;
use laravel::container::Container;
use laravel::foundation::{ApplicationBuilder, ServiceProvider};
use laravel::{Application, model};

use crate::config::mion::Mion;
use crate::http::guards::ApiKeyGuard;
use crate::http::handlers::{audiobookshelf, gpodder, health, media, server_settings};
use crate::http::middleware::{example_middleware, sync_origin_middleware};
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

fn maintenance_interval_secs(poll_interval_seconds: u64, refresh_interval_minutes: u32) -> u64 {
    if refresh_interval_minutes > 0 {
        u64::from(refresh_interval_minutes.clamp(15, 1440)) * 60
    } else {
        poll_interval_seconds.max(60)
    }
}

struct RuntimeDirsProvider;

impl ServiceProvider for RuntimeDirsProvider {
    async fn boot(&self, _app: &Container) -> laravel::Result<()> {
        let config = laravel::config();
        let mion = config.section::<Mion>();
        let base_path = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
        storage::ensure_runtime_dirs(mion, &base_path)?;
        MediaStorage::from_config(mion, &base_path)?;

        if crate::support::secret_box::app_key().is_none() {
            tracing::warn!(
                "APP_KEY is not set; encrypted cookies and sessions will fail with 500. Set APP_KEY=base64:<32 random bytes>."
            );
        }

        if should_start_background_scheduler() && !SCHEDULER_STARTED.swap(true, Ordering::SeqCst) {
            let mion_clone = mion.clone();
            laravel::task::spawn(async move {
                let initial_settings = server_settings::load_settings(&mion_clone).await;
                let mut interval_secs = maintenance_interval_secs(
                    mion_clone.poll_interval_seconds,
                    initial_settings.refresh_interval_minutes,
                );
                tracing::info!(interval_secs, "built-in maintenance scheduler started");
                // Delay briefly so HTTP startup stays instant, then run an initial pass.
                tokio::time::sleep(Duration::from_secs(10)).await;
                loop {
                    match scheduler::run_maintenance_cycle(&mion_clone).await {
                        Ok(report) => {
                            tracing::info!(
                                refreshed = report.refreshed,
                                added_episodes = report.added_episodes,
                                downloaded = report.downloaded,
                                cleaned_up = report.cleaned_up,
                                backed_up = report.backed_up,
                                redownloaded = report.redownloaded,
                                sponsorblock_updated = report.sponsorblock_updated,
                                retried_downloads = report.retried_downloads,
                                digest_notifications = report.digest_notifications,
                                errors = report.errors,
                                "scheduled maintenance completed"
                            );
                        }
                        Err(err) => {
                            tracing::warn!(error = %err, "scheduled maintenance failed");
                        }
                    }
                    let settings = server_settings::load_settings(&mion_clone).await;
                    let next_interval_secs =
                        maintenance_interval_secs(mion_clone.poll_interval_seconds, settings.refresh_interval_minutes);
                    if next_interval_secs != interval_secs {
                        tracing::info!(
                            previous_interval_secs = interval_secs,
                            interval_secs = next_interval_secs,
                            "scheduled maintenance interval updated"
                        );
                    }
                    interval_secs = next_interval_secs;
                    tracing::debug!(interval_secs, "next scheduled maintenance cycle queued");
                    tokio::time::sleep(Duration::from_secs(interval_secs)).await;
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
                    route.get(
                        "/abs/api/libraries/{id}/personalized",
                        audiobookshelf::library_personalized,
                    );
                    route.get("/abs/api/libraries/{id}/search", audiobookshelf::library_search);
                    route.get("/abs/api/series/{id}", audiobookshelf::series_detail);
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
                    route.get("/abs/api/playlists", audiobookshelf::collections);
                    route.post("/abs/api/playlists", audiobookshelf::create_collection);
                    route.get("/abs/api/playlists/{id}", audiobookshelf::collection);
                    route.patch("/abs/api/playlists/{id}", audiobookshelf::update_collection);
                    route.delete("/abs/api/playlists/{id}", audiobookshelf::delete_collection);
                    route.post("/abs/api/playlists/{id}/item", audiobookshelf::collection_add_book);
                    route.delete("/abs/api/playlists/{id}/item", audiobookshelf::collection_remove_book);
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
                    route.get("/api/2/settings/{username}/{scope}", gpodder::get_settings);
                    route.post("/api/2/settings/{username}/{scope}", gpodder::post_settings);
                    route.get("/api/2/favorites/{username}", gpodder::get_favorites);
                    route.post("/api/2/favorites/{username}", gpodder::post_favorite);
                    route.delete("/api/2/favorites/{username}", gpodder::delete_favorite);
                    route.get("/api/2/chapters/{username}", gpodder::get_chapters);
                    route.post("/api/2/chapters/{username}", gpodder::post_chapters);
                    route.post("/api/2/lists/{username}/create.json", gpodder::create_list);
                    route.get("/api/2/lists/{username}", gpodder::get_lists);
                    route.get("/api/2/lists/{username}/list/{slug}", gpodder::get_list);
                    route.put("/api/2/lists/{username}/list/{slug}", gpodder::update_list);
                    route.delete("/api/2/lists/{username}/list/{slug}", gpodder::delete_list);
                    route.get("/api/2/updates/{username}/{device}", gpodder::get_updates);
                    // Nextcloud gPodder Sync compatibility (AntennaPod Nextcloud mode)
                    route.get(
                        "/index.php/apps/gpoddersync/subscriptions",
                        gpodder::nextcloud_subscriptions,
                    );
                    route.post(
                        "/index.php/apps/gpoddersync/subscription_change/create",
                        gpodder::nextcloud_subscription_change,
                    );
                    route.get(
                        "/index.php/apps/gpoddersync/episode_action",
                        gpodder::nextcloud_episode_actions,
                    );
                    route.post(
                        "/index.php/apps/gpoddersync/episode_action/create",
                        gpodder::nextcloud_episode_action_change,
                    );
                    route.get("/index.php/apps/gpoddersync/device_updates", gpodder::nextcloud_updates);
                });
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(example_middleware);
            });
            middleware.api(|api| {
                api.append(sync_origin_middleware);
            });
        })
}

/// Builds the application builder, ensuring a persisted `APP_KEY` is available.
///
/// When `APP_KEY` is unset, a key is read from (or generated and written to)
/// `<DATA_DIR>/app_key` and supplied to the application environment.
///
/// # Errors
///
/// Returns a message when the key cannot be generated or persisted.
pub fn configure_with_app_key() -> Result<ApplicationBuilder, String> {
    let key = crate::support::secret_box::ensure_app_key()?;
    Ok(configure().with_env("APP_KEY", key))
}

#[must_use]
pub fn create() -> Application {
    configure().create()
}

#[cfg(test)]
mod tests {
    use super::maintenance_interval_secs;

    #[test]
    fn maintenance_interval_clamps_and_falls_back() {
        assert_eq!(maintenance_interval_secs(30, 0), 60);
        assert_eq!(maintenance_interval_secs(120, 0), 120);
        assert_eq!(maintenance_interval_secs(3600, 5), 15 * 60);
        assert_eq!(maintenance_interval_secs(3600, 60), 60 * 60);
        assert_eq!(maintenance_interval_secs(3600, 2000), 1440 * 60);
    }
}
