mod download;
mod range;
mod stream;
mod usage;

use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use serde_json::json;

use crate::config::mion::Mion;
use crate::models::{Episode, EpisodeFile, User};
use crate::services::transcode;
use crate::support::api_error::ApiError;
use crate::support::media_storage::{MediaStorage, StorageError};

pub(crate) use download::remove_episode_download;
pub use download::{delete_download, download};
pub use range::{ByteRange, RangeParseError, if_range_matches, parse_byte_range};
pub use stream::stream_episode;
pub(crate) use stream::{serve_stored_media, stream_episode_for_user, stream_episode_object};
pub use usage::storage_usage;

/// `GET /api/v1/media/capabilities` — audio delivery capabilities for the player UI.
pub async fn capabilities(Authenticated(_user): Authenticated<User>, mion: Section<Mion>) -> Json<serde_json::Value> {
    Json(json!({
        "proxy_enabled": mion.media_proxy_enabled,
        "transcode_enabled": mion.audio_transcode_enabled,
        "transcode_cache_enabled": mion.audio_transcode_cache_enabled,
        "qualities": transcode::quality_list(),
        "default_quality": "original",
    }))
}

async fn find_accessible_episode(user_id: u64, episode_id: u64) -> laravel::Result<Option<Episode>> {
    crate::services::access::accessible_episode(user_id, episode_id).await
}

async fn active_episode_file(episode_id: u64) -> laravel::Result<Option<EpisodeFile>> {
    EpisodeFile::first_where(EpisodeFile::episode_id.eq(episode_id) & EpisodeFile::deleted_at.is_null()).await
}

async fn episode_exists_file(episode_id: u64) -> laravel::Result<bool> {
    Ok(active_episode_file(episode_id).await?.is_some())
}

fn media_storage(mion: &Mion) -> Result<MediaStorage, ApiError> {
    let base_path = laravel::config().app.base_path.clone();
    MediaStorage::from_config(mion, &base_path).map_err(map_storage_error)
}

fn map_storage_error(err: StorageError) -> ApiError {
    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "STORAGE_ERROR", err.to_string())
}
