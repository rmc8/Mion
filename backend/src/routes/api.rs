use laravel::auth::Authenticate;
use laravel::prelude::*;
use serde_json::json;

use crate::http::guards::ApiKeyGuard;
use crate::http::handlers::{api_keys, auth, episodes, invites, media, podcasts, setup};
use crate::support::api_error::ApiError;

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));

    route.get("/setup/status", setup::status);
    route.post("/setup", setup::store);
    route.post("/auth/login", auth::login);

    route.middleware(Authenticate::via::<ApiKeyGuard>()).group(|route| {
        route.get("/auth/me", auth::me);
        route.patch("/auth/password", auth::update_password);

        route.get("/api-keys", api_keys::index);
        route.post("/api-keys", api_keys::store);
        route.delete("/api-keys/{id}", api_keys::destroy);

        route.post("/invites", invites::store);

        route.get("/podcasts", podcasts::index);
        route.post("/podcasts", podcasts::store);
        route.get("/podcasts/{id}", podcasts::show);
        route.patch("/podcasts/{id}/settings", podcasts::update_settings);
        route.post("/podcasts/{id}/refresh", podcasts::refresh);
        route.delete("/subscriptions/{podcast_id}", podcasts::unsubscribe);

        route.get("/episodes", episodes::index);
        route.get("/episodes/{id}", episodes::show);
        route.post("/episodes/{id}/download", media::download);
        route.delete("/episodes/{id}/download", media::delete_download);

        route.get("/storage/usage", media::storage_usage);
    });

    route.fallback(async || ApiError::not_found("API endpoint not found."));
}
