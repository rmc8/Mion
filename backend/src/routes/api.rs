use laravel::auth::Authenticate;
use laravel::http::middleware::{LimitBody, LimitUploads};
use laravel::prelude::*;
use serde_json::json;

use crate::http::guards::ApiKeyGuard;
use crate::http::handlers::{
    api_keys, auth, cast, ecosystem, episode_bookmarks, episode_summary, episodes, external_player,
    favorite_categories, favorites, feeds, history, inbox, invites, jobs, library, listening_events, local, mcp, media,
    metrics, nfo, oidc, onboarding, opml, pairing, passkeys, person_follows, playlists, podcast_covers, podcast_index,
    podcasts, progress, push, queue, saved_searches, search, semantic, server_settings, setup, shares, smart_playlists,
    stash, stats, sync, tags, transcripts, users,
};
use crate::services::scheduler;
use crate::support::api_error::ApiError;

pub fn routes(route: &mut Router) {
    route.get("/version", async || {
        let config = laravel::config();
        let mion = config.section::<crate::config::mion::Mion>();
        Json(json!({
            "mion": env!("CARGO_PKG_VERSION"),
            "laravel": laravel::VERSION,
            "api_version": "v1",
            "capabilities": {
                "sync_events": true,
                "sync_event_replay": true,
                "progress_update_id": true,
                "backup_download": true,
                "backup_restore": true,
                "api_key_rotation": true,
                "api_key_scopes": ["full", "mobile"],
                "pairing_codes": true,
                "gpodder_nextcloud": true,
                "downloaded_feed_filters": true,
                "apple_podcasts_url": true,
                "ytdlp_sources": mion.ytdlp_enabled,
                "media_proxy": mion.media_proxy_enabled,
                "transcode": mion.audio_transcode_enabled,
            },
        }))
    });
    route.get("/openapi.json", async || {
        (
            [(http::header::CONTENT_TYPE, "application/json")],
            include_str!("../../openapi.json"),
        )
    });

    route.get("/setup/status", setup::status);
    route.post("/setup", setup::store);
    route.post("/auth/login", auth::login);
    route.post("/auth/logout", auth::logout);
    route.post("/auth/password/forgot", auth::forgot_password);
    route.post("/auth/password/reset", auth::reset_password);
    route.post("/auth/passkeys/login/start", passkeys::login_start);
    route.post("/auth/passkeys/login/finish", passkeys::login_finish);
    route.post("/pairing/exchange", pairing::exchange);
    route.get("/auth/oidc/config", oidc::config);
    route.get("/auth/oidc/login", oidc::login);
    route.get("/auth/oidc/callback", oidc::callback);
    route.get("/podcasts/{id}/cover", podcast_covers::show);
    route.get("/feeds/downloaded/{filename}", feeds::downloaded);
    route.get("/feeds/downloaded/{filename}/media/{episode_id}", feeds::media);
    route.get("/players/{token}/media/{episode_id}", ecosystem::media);
    route.get("/cast/media/{id}", cast::media);
    route.get("/external/media/{episode_id}", external_player::external_media);
    route.get("/shares/{token}", shares::public_show);
    route.get("/shares/{token}/media", shares::public_media);
    route.get("/feeds/downloaded/{filename}/stash/{item_id}", feeds::stash_media);

    route.middleware(Authenticate::via::<ApiKeyGuard>()).group(|route| {
        route.get("/auth/me", auth::me);
        route.patch("/auth/profile", auth::update_profile);
        route.get("/users/{id}/avatar", auth::user_avatar);
        route.get("/onboarding", onboarding::status);
        route.get("/jobs", jobs::index);
        route.delete("/jobs", jobs::clear);
        route.post("/jobs/{id}/cancel", jobs::cancel);
        route.get("/sync/events", sync::events);
        route.get("/history", history::index);
        route.get("/inbox", inbox::index);
        route.post("/inbox/archive", inbox::archive);
        route.post("/inbox/unarchive", inbox::unarchive);
        route.get("/notes/search", library::search_notes);
        route.patch("/auth/password", auth::update_password);
        route.get("/auth/mfa", auth::mfa_status);
        route.post("/auth/mfa/setup", auth::mfa_setup);
        route.post("/auth/mfa/enable", auth::mfa_enable);
        route.post("/auth/mfa/disable", auth::mfa_disable);
        route.get("/auth/passkeys", passkeys::index);
        route.post("/auth/passkeys/register/start", passkeys::register_start);
        route.post("/auth/passkeys/register/finish", passkeys::register_finish);
        route.delete("/auth/passkeys/{id}", passkeys::destroy);
        route.post("/feeds/downloaded/token", feeds::issue_token);
        route.get("/stash", stash::index);
        route.post("/stash", stash::store);
        route.get("/stash/{id}/media", stash::media_stream);
        route.post("/stash/{id}/retry", stash::retry);
        route.delete("/stash/{id}", stash::destroy);

        route.get("/push/config", push::config);
        route.get("/push/preferences", push::preferences);
        route.patch("/push/preferences", push::update_preferences);
        route.get("/push/history", push::history);
        route.post("/push/subscriptions", push::subscribe);
        route.post("/push/unsubscribe", push::unsubscribe);
        route.post("/push/test", push::test);
        route.get("/api-keys", api_keys::index);
        route.post("/api-keys", api_keys::store);
        route.delete("/api-keys/{id}", api_keys::destroy);
        route.post("/api-keys/{id}/rotate", api_keys::rotate);
        route.post("/auth/api-key/rotate", api_keys::rotate_current);
        route.post("/pairing/codes", pairing::create_code);

        route.post("/invites", invites::store);

        route.get("/podcasts", podcasts::index);
        route.get("/podcasts/search", search::index);
        route.get("/podcasts/top", search::top);
        route.get("/podcasts/preview", search::preview);
        route.get("/podcasts/podcastindex/config", podcast_index::podcastindex_config);
        route.get("/podcasts/podcastindex/search", podcast_index::podcastindex_search);
        route.get("/podcasts/podcastindex/trending", podcast_index::podcastindex_trending);
        route.get("/podcasts/https-upgrades", podcasts::https_upgrades);
        route.post("/podcasts/{id}/upgrade-url", podcasts::upgrade_url);
        route.get("/library/search", library::search);
        route.post("/library/bulk", library::bulk);
        route.get("/library/m3u", ecosystem::library_m3u);
        route.get("/saved-searches", saved_searches::index);
        route.post("/saved-searches", saved_searches::store);
        route.delete("/saved-searches/{id}", saved_searches::destroy);
        route.post("/saved-searches/{id}/queue", saved_searches::enqueue);
        route.get("/smart-playlists", smart_playlists::index);
        route.post("/smart-playlists", smart_playlists::store);
        route.get("/smart-playlists/{id}", smart_playlists::show);
        route.patch("/smart-playlists/{id}", smart_playlists::update);
        route.delete("/smart-playlists/{id}", smart_playlists::destroy);
        route.get("/smart-playlists/{id}/episodes", smart_playlists::episodes);
        route.post("/smart-playlists/{id}/queue", smart_playlists::enqueue);
        route.post("/podcasts", podcasts::store);
        route
            .post("/local/episodes", local::upload)
            .middleware(LimitUploads::megabytes(1024));
        route.post("/podcasts/{id}/local/rescan", local::rescan);
        route.get("/podcasts/{id}", podcasts::show);
        route.get("/podcasts/{id}/m3u", ecosystem::podcast_m3u);
        route.get("/podcasts/{id}/nfo", nfo::podcast);
        route.patch("/podcasts/{id}/settings", podcasts::update_settings);
        route.patch("/podcasts/{id}/processing", podcasts::update_processing);
        route.patch("/podcasts/{id}/sharing", podcasts::update_sharing);
        route.patch("/podcasts/{id}/metadata", podcasts::update_metadata);
        route.delete("/podcasts/{id}/metadata", podcasts::reset_metadata);
        route.post("/podcasts/{id}/refresh", podcasts::refresh);
        route.post("/podcasts/{id}/youtube/backfill", podcasts::youtube_backfill);
        route.post("/podcasts/{podcast_id}/tags", tags::attach);
        route.delete("/podcasts/{podcast_id}/tags/{tag_id}", tags::detach);
        route.post("/podcasts/{id}/favorite", favorites::favorite_podcast);
        route.delete("/podcasts/{id}/favorite", favorites::unfavorite_podcast);
        route.get("/person-follows", person_follows::index);
        route.get("/person-follows/suggestions", person_follows::suggestions);
        route.get("/person-follows/episodes", person_follows::feed);
        route.post("/person-follows", person_follows::store);
        route.delete("/person-follows/{id}", person_follows::destroy);
        route.get("/person-follows/{id}/episodes", person_follows::episodes);
        route.get("/favorite-categories", favorite_categories::index);
        route.post("/favorite-categories", favorite_categories::store);
        route.patch("/favorite-categories/{id}", favorite_categories::update);
        route.delete("/favorite-categories/{id}", favorite_categories::destroy);
        route.post("/favorite-categories/{id}/items", favorite_categories::add_item);
        route.delete(
            "/favorite-categories/{id}/items/{item_type}/{item_id}",
            favorite_categories::remove_item,
        );
        route.delete("/subscriptions/{podcast_id}", podcasts::unsubscribe);

        route.get("/tags", tags::index);
        route.post("/tags", tags::store);
        route.delete("/tags/{id}", tags::destroy);

        route.get("/episodes", episodes::index);
        route.get("/episodes/{id}", episodes::show);
        route.get("/episodes/{id}/nfo", nfo::episode);
        route.get("/episodes/{id}/stream-url", ecosystem::episode_stream_url);
        route.post("/episodes/{id}/external-url", external_player::episode_external_url);
        route.patch("/episodes/{id}/metadata", episodes::update_metadata);
        route.get("/episodes/{id}/chapters", episodes::chapters);
        route.put("/episodes/{id}/chapters", episodes::update_chapters);
        route.delete("/episodes/{id}/chapters", episodes::reset_chapters);
        route.get("/episodes/{id}/skip-segments", episodes::skip_segments);
        route.post("/episodes/{id}/cut", episodes::generate_cut);
        route.get("/episodes/{id}/summary", episode_summary::show);
        route.post("/episodes/{id}/summary", episode_summary::generate);
        route.post("/episodes/{id}/skip-segments/detect", episodes::detect_skip_segments);
        route.post(
            "/episodes/{id}/skip-segments/{segment_id}/report",
            episodes::report_skip_segment,
        );
        route.get("/episodes/{id}/transcript", transcripts::show);
        route.post("/episodes/{id}/transcribe", transcripts::transcribe);
        route.get("/transcripts/search", transcripts::search);
        route.get("/semantic/search", semantic::search);
        route.post("/semantic/ask", semantic::ask);
        route.get("/semantic/status", semantic::status);
        route.post("/semantic/reindex", semantic::reindex);
        route.post("/episodes/{id}/favorite", favorites::favorite_episode);
        route.get("/bookmarks", episode_bookmarks::index_all);
        route.post("/bookmarks/import", episode_bookmarks::import);
        route.get("/episodes/{id}/bookmarks", episode_bookmarks::index);
        route.post("/episodes/{id}/bookmarks", episode_bookmarks::store);
        route.patch("/episodes/{id}/bookmarks/{bookmark_id}", episode_bookmarks::update);
        route.delete("/episodes/{id}/bookmarks/{bookmark_id}", episode_bookmarks::destroy);
        route.get("/episodes/{id}/shares", shares::index);
        route.post("/episodes/{id}/shares", shares::create);
        route.delete("/episodes/{id}/shares/{share_id}", shares::destroy);
        route.delete("/episodes/{id}/favorite", favorites::unfavorite_episode);
        route.post("/episodes/{id}/download", media::download);
        route.delete("/episodes/{id}/download", media::delete_download);
        route.get("/media/capabilities", media::capabilities);

        route.get("/progress", progress::index);
        route.post("/progress", progress::store);
        route.get("/listening-events", listening_events::index);
        route.post("/listening-events", listening_events::store);
        route.get("/stats/overview", stats::overview);
        route.get("/stats/downloads", stats::downloads);

        route.get("/queue", queue::index);
        route.get("/queue/m3u", ecosystem::queue_m3u);
        route.post("/queue", queue::store);
        route.put("/queue/reorder", queue::reorder);
        route.delete("/queue/{episode_id}", queue::destroy);
        route.delete("/queue", queue::clear);

        route.get("/playlists", playlists::index);
        route.post("/playlists", playlists::store);
        route.get("/playlists/{id}", playlists::show);
        route.get("/playlists/{id}/m3u", ecosystem::playlist_m3u);
        route.patch("/playlists/{id}", playlists::update_playlist);
        route.delete("/playlists/{id}", playlists::destroy);
        route.post("/playlists/{id}/items", playlists::add_item);
        route.delete("/playlists/{id}/items/{episode_id}", playlists::remove_item);
        route.put("/playlists/{id}/reorder", playlists::reorder);
        route.post("/playlists/{id}/queue", playlists::enqueue);

        route.get("/storage/usage", media::storage_usage);

        route.get("/opml/export", opml::export);
        route.post("/opml/import", opml::import);
        route.post("/maintenance/run", scheduler::run_now);
        route.post("/cast/sessions", cast::create_session);

        route.get("/users", users::index);
        route.patch("/users/{id}", users::update_user);

        route.get("/settings/server", server_settings::show);
        route.patch("/settings/server", server_settings::update);
        route.post("/settings/webhook/test", server_settings::test_webhook);
        route.post("/settings/smtp/test", server_settings::test_smtp);
        route.post("/settings/transcription/test", server_settings::test_transcription);
        route.post("/settings/embedding/test", server_settings::test_embedding);
        route.get("/settings/models", server_settings::list_models);
        route.get("/system/info", server_settings::system_info);
        route.get("/system/features", metrics::features);
        route.get("/system/backup", server_settings::backup);
        route
            .post("/system/backup/restore", server_settings::restore_backup)
            .middleware(LimitBody::megabytes(512));

        route.get("/mcp", mcp::info);
        route.post("/mcp", mcp::handle);
    });

    route.fallback(async || ApiError::not_found("API endpoint not found."));
}
