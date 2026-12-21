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
use crate::support::media_storage::MediaStorage;
use crate::support::storage;

laravel::db::migrations!(fn migrations = "database/migrations");

struct RuntimeDirsProvider;

impl ServiceProvider for RuntimeDirsProvider {
    async fn boot(&self, _app: &Container) -> laravel::Result<()> {
        let config = laravel::config();
        let mion = config.section::<Mion>();
        let base_path = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
        storage::ensure_runtime_dirs(mion, &base_path)?;
        MediaStorage::from_config(mion, &base_path)?;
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
