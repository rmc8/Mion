use laravel::model::create;
use laravel::prelude::*;
use serde_json::json;

use crate::models::{Episode, FavoriteEpisode, FavoritePodcast, User};
use crate::support::api_error::ApiError;

pub async fn favorite_podcast(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    let subscribed = crate::services::access::can_access_podcast(user.id, id).await?;

    if !subscribed {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    }

    let existing =
        FavoritePodcast::first_where(FavoritePodcast::user_id.eq(user.id) & FavoritePodcast::podcast_id.eq(id)).await?;

    if existing.is_none() {
        create!(FavoritePodcast {
            user_id: user.id,
            podcast_id: id,
        })
        .await?;
    }

    crate::events::publish_sync(user.id, "podcasts");
    Ok(Json(json!({ "favorited": true })).into_response())
}

pub async fn unfavorite_podcast(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    if let Some(fav) =
        FavoritePodcast::first_where(FavoritePodcast::user_id.eq(user.id) & FavoritePodcast::podcast_id.eq(id)).await?
    {
        fav.delete().await?;
    }
    crate::http::handlers::favorite_categories::purge_item(user.id, "podcast", id).await?;

    crate::events::publish_sync(user.id, "podcasts");
    Ok(Json(json!({ "favorited": false })).into_response())
}

pub async fn favorite_episode(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    let Some(episode) = Episode::find(id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };

    let subscribed = crate::services::access::can_access_podcast(user.id, episode.podcast_id).await?;

    if !subscribed {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    }

    let existing =
        FavoriteEpisode::first_where(FavoriteEpisode::user_id.eq(user.id) & FavoriteEpisode::episode_id.eq(id)).await?;

    if existing.is_none() {
        create!(FavoriteEpisode {
            user_id: user.id,
            episode_id: id,
        })
        .await?;
    }

    crate::events::publish_sync(user.id, "podcasts");
    Ok(Json(json!({ "favorited": true })).into_response())
}

pub async fn unfavorite_episode(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    if let Some(fav) =
        FavoriteEpisode::first_where(FavoriteEpisode::user_id.eq(user.id) & FavoriteEpisode::episode_id.eq(id)).await?
    {
        fav.delete().await?;
    }
    crate::http::handlers::favorite_categories::purge_item(user.id, "episode", id).await?;

    crate::events::publish_sync(user.id, "podcasts");
    Ok(Json(json!({ "favorited": false })).into_response())
}
