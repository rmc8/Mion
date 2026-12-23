use std::collections::HashMap;

use laravel::db;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::events::publish_sync;
use crate::http::handlers::queue;
use crate::models::{Episode, Playlist, PlaylistItem, Podcast, User};
use crate::support::api_error::ApiError;
use crate::support::artwork::episode_value;

#[laravel::input]
#[validate(authenticated)]
pub struct CreatePlaylistRequest {
    #[validate(required, max_length(160))]
    pub name: String,
    #[validate(max_length(1000))]
    pub description: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct AddPlaylistItemRequest {
    pub episode_id: u64,
}

#[laravel::input]
#[validate(authenticated)]
pub struct EnqueuePlaylistRequest {
    pub mode: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ReorderPlaylistRequest {
    pub episode_ids: Vec<u64>,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Vec<Playlist>>> {
    let playlists = Playlist::query()
        .filter(Playlist::user_id.eq(user.id))
        .order_by(Playlist::created_at.desc())
        .get()
        .await?;
    Ok(Json(playlists))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<CreatePlaylistRequest>,
) -> laravel::Result<Response> {
    let name = input.name.trim();
    if name.is_empty() {
        return Ok(ApiError::bad_request("Playlist name must not be empty.").into_response());
    }

    let playlist = create!(Playlist {
        user_id: user.id,
        name,
        description: input.description.as_deref(),
    })
    .await?;
    publish_sync(user.id, "playlists");
    Ok((StatusCode::CREATED, Json(playlist)).into_response())
}

pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(playlist) = Playlist::first_where(Playlist::id.eq(id) & Playlist::user_id.eq(user.id)).await? else {
        return Ok(ApiError::not_found("Playlist not found.").into_response());
    };

    let items = PlaylistItem::query()
        .filter(PlaylistItem::playlist_id.eq(playlist.id))
        .order_by(PlaylistItem::position.asc())
        .get()
        .await?;

    let episode_ids: Vec<u64> = items.iter().map(|item| item.episode_id).collect();
    let episodes: HashMap<u64, Episode> = if episode_ids.is_empty() {
        HashMap::new()
    } else {
        Episode::query()
            .filter(Episode::id.is_in(episode_ids))
            .get()
            .await?
            .into_iter()
            .map(|episode| (episode.id, episode))
            .collect()
    };
    let mut podcast_ids: Vec<u64> = episodes.values().map(|episode| episode.podcast_id).collect();
    podcast_ids.sort_unstable();
    podcast_ids.dedup();
    let podcast_speeds = crate::http::handlers::podcasts::podcast_speeds_for_user(user.id, &podcast_ids).await?;
    let podcasts: HashMap<u64, Podcast> = if podcast_ids.is_empty() {
        HashMap::new()
    } else {
        Podcast::query()
            .filter(Podcast::id.is_in(podcast_ids))
            .get()
            .await?
            .into_iter()
            .map(|podcast| (podcast.id, podcast))
            .collect()
    };
    let payload: Vec<serde_json::Value> = items
        .into_iter()
        .map(|item| {
            let mut value = serde_json::to_value(&item).unwrap_or_else(|_| json!({}));
            if let Some(object) = value.as_object_mut()
                && let Some(episode) = episodes.get(&item.episode_id)
            {
                object.insert(
                    "episode".to_string(),
                    episode_value(
                        episode,
                        podcasts.get(&episode.podcast_id),
                        podcast_speeds.get(&episode.podcast_id).copied().unwrap_or(1.0),
                    ),
                );
            }
            value
        })
        .collect();

    Ok(Json(json!({
        "playlist": playlist,
        "items": payload,
    }))
    .into_response())
}

pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(playlist) = Playlist::first_where(Playlist::id.eq(id) & Playlist::user_id.eq(user.id)).await? else {
        return Ok(ApiError::not_found("Playlist not found.").into_response());
    };

    playlist.delete().await?;
    publish_sync(user.id, "playlists");
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub async fn add_item(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<AddPlaylistItemRequest>,
) -> laravel::Result<Response> {
    let Some(playlist) = Playlist::first_where(Playlist::id.eq(id) & Playlist::user_id.eq(user.id)).await? else {
        return Ok(ApiError::not_found("Playlist not found.").into_response());
    };

    let Some(episode) = Episode::find(input.episode_id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };

    if !crate::services::access::can_access_podcast(user.id, episode.podcast_id).await? {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    }

    if let Some(existing) =
        PlaylistItem::first_where(PlaylistItem::playlist_id.eq(playlist.id) & PlaylistItem::episode_id.eq(episode.id))
            .await?
    {
        return Ok(Json(existing).into_response());
    }

    let playlist_id = playlist.id;
    let episode_id = episode.id;
    let item = db::transaction(async |_| {
        let max_pos = db::query!("SELECT MAX(position) FROM playlist_items WHERE playlist_id = {playlist_id}")
            .scalar::<Option<i64>>()
            .await?
            .flatten()
            .unwrap_or(-1);

        create!(PlaylistItem {
            playlist_id,
            episode_id,
            position: max_pos.saturating_add(1),
        })
        .await
    })
    .await?;

    publish_sync(user.id, "playlists");
    Ok((StatusCode::CREATED, Json(item)).into_response())
}

pub async fn reorder(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<ReorderPlaylistRequest>,
) -> laravel::Result<Response> {
    let Some(playlist) = Playlist::first_where(Playlist::id.eq(id) & Playlist::user_id.eq(user.id)).await? else {
        return Ok(ApiError::not_found("Playlist not found.").into_response());
    };
    db::transaction(async |_| {
        for (index, episode_id) in input.episode_ids.iter().enumerate() {
            let position = i64::try_from(index).unwrap_or(i64::MAX);
            if let Some(mut item) = PlaylistItem::first_where(
                PlaylistItem::playlist_id.eq(playlist.id) & PlaylistItem::episode_id.eq(*episode_id),
            )
            .await?
            {
                update!(item { position }).await?;
            }
        }
        Ok(())
    })
    .await?;
    publish_sync(user.id, "playlists");
    Ok(Json(json!({ "status": "reordered" })).into_response())
}

pub async fn remove_item(
    Authenticated(user): Authenticated<User>,
    Params((id, episode_id)): Params<(u64, u64)>,
) -> laravel::Result<Response> {
    let Some(playlist) = Playlist::first_where(Playlist::id.eq(id) & Playlist::user_id.eq(user.id)).await? else {
        return Ok(ApiError::not_found("Playlist not found.").into_response());
    };

    let Some(item) =
        PlaylistItem::first_where(PlaylistItem::playlist_id.eq(playlist.id) & PlaylistItem::episode_id.eq(episode_id))
            .await?
    else {
        return Ok(ApiError::not_found("Playlist item not found.").into_response());
    };

    item.delete().await?;
    publish_sync(user.id, "playlists");
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub async fn enqueue(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<EnqueuePlaylistRequest>,
) -> laravel::Result<Response> {
    let Some(playlist) = Playlist::first_where(Playlist::id.eq(id) & Playlist::user_id.eq(user.id)).await? else {
        return Ok(ApiError::not_found("Playlist not found.").into_response());
    };

    let mode = input.mode.as_deref().unwrap_or("append");
    if !matches!(mode, "play_next" | "append") {
        return Ok(ApiError::bad_request("mode must be 'play_next' or 'append'.").into_response());
    }

    let items = PlaylistItem::query()
        .filter(PlaylistItem::playlist_id.eq(playlist.id))
        .order_by(PlaylistItem::position.asc())
        .get()
        .await?;

    // `play_next` inserts each episode at the front, so reverse to keep playlist order.
    let ordered: Vec<u64> = if mode == "play_next" {
        items.into_iter().rev().map(|item| item.episode_id).collect()
    } else {
        items.into_iter().map(|item| item.episode_id).collect()
    };

    for episode_id in &ordered {
        queue::add_episode_to_queue(user.id, *episode_id, mode).await?;
    }

    Ok(Json(json!({ "enqueued": ordered.len() })).into_response())
}

pub async fn update_playlist(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<CreatePlaylistRequest>,
) -> laravel::Result<Response> {
    let Some(mut playlist) = Playlist::first_where(Playlist::id.eq(id) & Playlist::user_id.eq(user.id)).await? else {
        return Ok(ApiError::not_found("Playlist not found.").into_response());
    };

    let name = input.name.trim();
    if name.is_empty() {
        return Ok(ApiError::bad_request("Playlist name must not be empty.").into_response());
    }

    update!(playlist {
        name,
        description: input.description.as_deref(),
    })
    .await?;
    publish_sync(user.id, "playlists");
    Ok(Json(playlist).into_response())
}
