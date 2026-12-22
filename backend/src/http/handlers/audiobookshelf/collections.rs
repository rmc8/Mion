use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::models::{Playlist, PlaylistItem};

use super::LIBRARY_ID;
use super::auth::{json_error, read_json_body, request_user, unauthorized};
use super::serialize::{item_id, parse_episode_id};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CollectionBody {
    name: Option<String>,
    description: Option<String>,
    books: Option<Vec<String>>,
}

async fn collection_json(playlist: &Playlist) -> laravel::Result<Value> {
    let items = PlaylistItem::query()
        .filter(PlaylistItem::playlist_id.eq(playlist.id))
        .order_by(PlaylistItem::position.asc())
        .get()
        .await?;
    let books: Vec<String> = items.iter().map(|item| item_id(item.episode_id)).collect();
    let created_ms = playlist.created_at.as_second() * 1000;
    Ok(json!({
        "id": playlist.id.to_string(),
        "libraryId": LIBRARY_ID,
        "name": playlist.name,
        "description": playlist.description,
        "books": books,
        "lastUpdated": playlist.updated_at.as_second() * 1000,
        "createdAt": created_ms
    }))
}

async fn add_collection_books(user_id: u64, playlist_id: u64, books: &[String]) -> laravel::Result<()> {
    for raw in books {
        let Some(episode_id) = parse_episode_id(raw) else {
            continue;
        };
        let Some(episode) = crate::services::access::accessible_episode(user_id, episode_id).await? else {
            continue;
        };
        if PlaylistItem::first_where(
            PlaylistItem::playlist_id.eq(playlist_id) & PlaylistItem::episode_id.eq(episode.id),
        )
        .await?
        .is_some()
        {
            continue;
        }
        let last = PlaylistItem::query()
            .filter(PlaylistItem::playlist_id.eq(playlist_id))
            .order_by(PlaylistItem::position.desc())
            .limit(1)
            .get()
            .await?;
        let next_position = last.first().map_or(0, |item| item.position.saturating_add(1));
        create!(PlaylistItem {
            playlist_id,
            episode_id: episode.id,
            position: next_position,
        })
        .await?;
    }
    Ok(())
}

/// `GET /abs/api/collections`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn collections(request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let playlists = Playlist::query()
        .filter(Playlist::user_id.eq(user.id))
        .order_by(Playlist::created_at.desc())
        .get()
        .await?;
    let mut results = Vec::with_capacity(playlists.len());
    for playlist in &playlists {
        results.push(collection_json(playlist).await?);
    }
    Ok(Json(json!({ "collections": results, "total": results.len() })).into_response())
}

/// `POST /abs/api/collections`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn create_collection(request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(bytes) = read_json_body(request, 64 * 1024).await else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid request body"));
    };
    let Ok(body) = serde_json::from_slice::<CollectionBody>(&bytes) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid JSON body"));
    };
    let name = body.name.as_deref().map(str::trim).filter(|value| !value.is_empty());
    let Some(name) = name else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Collection name is required"));
    };
    let playlist = create!(Playlist {
        user_id: user.id,
        name,
        description: body.description.as_deref(),
    })
    .await?;
    if let Some(books) = body.books.as_deref() {
        add_collection_books(user.id, playlist.id, books).await?;
    }
    let json = collection_json(&playlist).await?;
    Ok((StatusCode::CREATED, Json(json)).into_response())
}

/// `GET /abs/api/collections/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn collection(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(collection_id) = id.parse::<u64>() else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid collection id"));
    };
    let Some(playlist) = Playlist::first_where(Playlist::id.eq(collection_id) & Playlist::user_id.eq(user.id)).await?
    else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Collection not found"));
    };
    Ok(Json(collection_json(&playlist).await?).into_response())
}

/// `PATCH /abs/api/collections/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn update_collection(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(collection_id) = id.parse::<u64>() else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid collection id"));
    };
    let Some(mut playlist) =
        Playlist::first_where(Playlist::id.eq(collection_id) & Playlist::user_id.eq(user.id)).await?
    else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Collection not found"));
    };
    let Some(bytes) = read_json_body(request, 64 * 1024).await else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid request body"));
    };
    let Ok(body) = serde_json::from_slice::<CollectionBody>(&bytes) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid JSON body"));
    };
    if let Some(name) = body.name.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        playlist.name = name.to_string();
    }
    if let Some(description) = body.description.as_deref() {
        let trimmed = description.trim();
        playlist.description = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }
    update!(playlist {
        name: playlist.name.clone(),
        description: playlist.description.clone(),
    })
    .await?;
    Ok(Json(collection_json(&playlist).await?).into_response())
}

/// `DELETE /abs/api/collections/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn delete_collection(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(collection_id) = id.parse::<u64>() else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid collection id"));
    };
    let Some(playlist) = Playlist::first_where(Playlist::id.eq(collection_id) & Playlist::user_id.eq(user.id)).await?
    else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Collection not found"));
    };
    playlist.delete().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `POST /abs/api/collections/{id}/book`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn collection_add_book(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(collection_id) = id.parse::<u64>() else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid collection id"));
    };
    let Some(playlist) = Playlist::first_where(Playlist::id.eq(collection_id) & Playlist::user_id.eq(user.id)).await?
    else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Collection not found"));
    };
    let Some(bytes) = read_json_body(request, 64 * 1024).await else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid request body"));
    };
    let Ok(body) = serde_json::from_slice::<CollectionBody>(&bytes) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid JSON body"));
    };
    if let Some(books) = body.books.as_deref() {
        add_collection_books(user.id, playlist.id, books).await?;
    }
    Ok(Json(collection_json(&playlist).await?).into_response())
}

/// `DELETE /abs/api/collections/{id}/book`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn collection_remove_book(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(collection_id) = id.parse::<u64>() else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid collection id"));
    };
    let Some(playlist) = Playlist::first_where(Playlist::id.eq(collection_id) & Playlist::user_id.eq(user.id)).await?
    else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Collection not found"));
    };
    let Some(bytes) = read_json_body(request, 64 * 1024).await else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid request body"));
    };
    let Ok(body) = serde_json::from_slice::<CollectionBody>(&bytes) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid JSON body"));
    };
    for raw in body.books.as_deref().unwrap_or(&[]) {
        let Some(episode_id) = parse_episode_id(raw) else {
            continue;
        };
        if let Some(item) = PlaylistItem::first_where(
            PlaylistItem::playlist_id.eq(playlist.id) & PlaylistItem::episode_id.eq(episode_id),
        )
        .await?
        {
            item.delete().await?;
        }
    }
    Ok(Json(collection_json(&playlist).await?).into_response())
}
