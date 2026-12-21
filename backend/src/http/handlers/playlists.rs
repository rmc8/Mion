use laravel::db;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::queue;
use crate::models::{Episode, Playlist, PlaylistItem, Subscription, User};
use crate::support::api_error::ApiError;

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

    Ok(Json(json!({
        "playlist": playlist,
        "items": items,
    }))
    .into_response())
}

pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(playlist) = Playlist::first_where(Playlist::id.eq(id) & Playlist::user_id.eq(user.id)).await? else {
        return Ok(ApiError::not_found("Playlist not found.").into_response());
    };

    playlist.delete().await?;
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

    let subscribed = Subscription::first_where(
        Subscription::user_id.eq(user.id)
            & Subscription::podcast_id.eq(episode.podcast_id)
            & Subscription::deleted_at.is_null(),
    )
    .await?
    .is_some();
    if !subscribed {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    }

    if let Some(existing) =
        PlaylistItem::first_where(PlaylistItem::playlist_id.eq(playlist.id) & PlaylistItem::episode_id.eq(episode.id))
            .await?
    {
        return Ok(Json(existing).into_response());
    }

    let playlist_id = playlist.id;
    let max_pos = db::query!("SELECT MAX(position) FROM playlist_items WHERE playlist_id = {playlist_id}")
        .scalar::<Option<i64>>()
        .await?
        .flatten()
        .unwrap_or(-1);

    let item = create!(PlaylistItem {
        playlist_id,
        episode_id: episode.id,
        position: max_pos.saturating_add(1),
    })
    .await?;

    Ok((StatusCode::CREATED, Json(item)).into_response())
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

    Ok(Json(playlist).into_response())
}
