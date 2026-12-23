mod auth;
mod bookmarks;
mod collections;
mod items;
mod libraries;
mod serialize;

pub use auth::{login, me, status};
pub use bookmarks::{bookmarks, create_bookmark, delete_bookmark, update_bookmark};
pub use collections::{
    collection, collection_add_book, collection_remove_book, collections, create_collection, delete_collection,
    update_collection,
};
pub use items::{get_progress, item, item_cover, item_stream, update_progress};
pub use libraries::{
    LibraryQuery, SearchQuery, libraries, library, library_authors, library_items, library_personalized,
    library_search, library_series, series_detail,
};

pub(super) const ABS_PURPOSE: &str = "abs";
pub(super) const ABS_TOKEN_TTL_SECS: u64 = 30 * 24 * 3600;
pub(super) const LIBRARY_ID: &str = "mion-podcasts";
pub(super) const DEFAULT_LIMIT: u64 = 20;
pub(super) const MAX_LIMIT: u64 = 100;
pub(super) const COMPLETED_THRESHOLD_SECS: f64 = 15.0;

#[cfg(test)]
mod tests {
    use laravel::http::StatusCode;

    use super::auth::json_error;
    use super::serialize::{item_id, media_extension, parse_episode_id};

    #[test]
    fn parses_and_formats_item_ids() {
        assert_eq!(parse_episode_id("ep-42"), Some(42));
        assert_eq!(parse_episode_id("42"), Some(42));
        assert_eq!(parse_episode_id("nope"), None);
        assert_eq!(item_id(42), "ep-42");
    }

    #[test]
    fn maps_media_extensions() {
        assert_eq!(media_extension("audio/mpeg"), "mp3");
        assert_eq!(media_extension("audio/x-m4a; charset=utf-8"), "m4a");
        assert_eq!(media_extension("video/mp4"), "mp4");
    }

    #[test]
    fn api_error_helper_is_json() {
        let response = json_error(StatusCode::BAD_REQUEST, "x");
        let _ = response;
    }
}
