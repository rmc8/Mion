use std::collections::HashMap;

use laravel::http::StatusCode;
use laravel::model::create;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::models::{Episode, FavoriteCategory, FavoriteCategoryItem, FavoriteEpisode, FavoritePodcast, User};
use crate::support::api_error::ApiError;

const ITEM_PODCAST: &str = "podcast";
const ITEM_EPISODE: &str = "episode";

#[laravel::input]
#[validate(authenticated)]
pub struct CategoryNameRequest {
    #[validate(required, max_length(60))]
    pub name: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CategoryItemRequest {
    pub item_type: String,
    pub item_id: u64,
}

fn normalize_item_type(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        ITEM_PODCAST => Some(ITEM_PODCAST),
        ITEM_EPISODE => Some(ITEM_EPISODE),
        _ => None,
    }
}

async fn find_owned(user_id: u64, id: u64) -> laravel::Result<Option<FavoriteCategory>> {
    FavoriteCategory::first_where(FavoriteCategory::id.eq(id) & FavoriteCategory::user_id.eq(user_id)).await
}

async fn name_exists(user_id: u64, name: &str, exclude_id: Option<u64>) -> laravel::Result<bool> {
    let mut query =
        FavoriteCategory::query().filter(FavoriteCategory::user_id.eq(user_id) & FavoriteCategory::name.eq(name));
    if let Some(id) = exclude_id {
        query = query.filter(FavoriteCategory::id.ne(id));
    }
    Ok(!query.limit(1).get().await?.is_empty())
}

async fn is_favorite_item(user_id: u64, item_type: &str, item_id: u64) -> laravel::Result<bool> {
    match item_type {
        ITEM_PODCAST => {
            if !crate::services::access::can_access_podcast(user_id, item_id).await? {
                return Ok(false);
            }
            Ok(FavoritePodcast::first_where(
                FavoritePodcast::user_id.eq(user_id) & FavoritePodcast::podcast_id.eq(item_id),
            )
            .await?
            .is_some())
        }
        ITEM_EPISODE => {
            let Some(episode) = Episode::find(item_id).await? else {
                return Ok(false);
            };
            if !crate::services::access::can_access_podcast(user_id, episode.podcast_id).await? {
                return Ok(false);
            }
            Ok(FavoriteEpisode::first_where(
                FavoriteEpisode::user_id.eq(user_id) & FavoriteEpisode::episode_id.eq(item_id),
            )
            .await?
            .is_some())
        }
        _ => Ok(false),
    }
}

/// `GET /api/v1/favorite-categories` — lists the user's favorite categories and their members.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let categories = FavoriteCategory::query()
        .filter(FavoriteCategory::user_id.eq(user.id))
        .order_by(FavoriteCategory::name.asc())
        .order_by(FavoriteCategory::id.asc())
        .get()
        .await?;
    if categories.is_empty() {
        return Ok(Json(Vec::<Value>::new()).into_response());
    }
    let category_ids: Vec<u64> = categories.iter().map(|category| category.id).collect();
    let items = FavoriteCategoryItem::query()
        .filter(FavoriteCategoryItem::category_id.is_in(category_ids))
        .get()
        .await?;

    let mut podcasts: HashMap<u64, Vec<u64>> = HashMap::new();
    let mut episodes: HashMap<u64, Vec<u64>> = HashMap::new();
    for item in items {
        match item.item_type.as_str() {
            ITEM_PODCAST => podcasts.entry(item.category_id).or_default().push(item.item_id),
            ITEM_EPISODE => episodes.entry(item.category_id).or_default().push(item.item_id),
            _ => {}
        }
    }

    let payload: Vec<Value> = categories
        .into_iter()
        .map(|category| {
            let mut podcast_ids = podcasts.remove(&category.id).unwrap_or_default();
            podcast_ids.sort_unstable();
            let mut episode_ids = episodes.remove(&category.id).unwrap_or_default();
            episode_ids.sort_unstable();
            let item_count = podcast_ids.len() + episode_ids.len();
            json!({
                "id": category.id,
                "name": category.name,
                "podcast_ids": podcast_ids,
                "episode_ids": episode_ids,
                "item_count": item_count,
            })
        })
        .collect();
    Ok(Json(payload).into_response())
}

/// `POST /api/v1/favorite-categories` — creates a category.
///
/// # Errors
///
/// Returns a database error if lookups or inserts fail.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<CategoryNameRequest>,
) -> laravel::Result<Response> {
    let name = input.name.trim();
    if name.is_empty() {
        return Ok(ApiError::bad_request("Category name must not be empty.").into_response());
    }
    if name_exists(user.id, name, None).await? {
        return Ok(ApiError::conflict("Category name already exists.").into_response());
    }
    let category = create!(FavoriteCategory { user_id: user.id, name }).await?;
    Ok((StatusCode::CREATED, Json(category)).into_response())
}

/// `PATCH /api/v1/favorite-categories/{id}` — renames a category.
///
/// # Errors
///
/// Returns a database error if lookups or updates fail.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<CategoryNameRequest>,
) -> laravel::Result<Response> {
    let Some(mut category) = find_owned(user.id, id).await? else {
        return Ok(ApiError::not_found("Category not found.").into_response());
    };
    let name = input.name.trim();
    if name.is_empty() {
        return Ok(ApiError::bad_request("Category name must not be empty.").into_response());
    }
    if name_exists(user.id, name, Some(category.id)).await? {
        return Ok(ApiError::conflict("Category name already exists.").into_response());
    }
    laravel::model::update!(category { name }).await?;
    Ok(Json(category).into_response())
}

/// `DELETE /api/v1/favorite-categories/{id}` — deletes a category.
///
/// # Errors
///
/// Returns a database error if lookups or deletes fail.
pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(category) = find_owned(user.id, id).await? else {
        return Ok(ApiError::not_found("Category not found.").into_response());
    };
    let items = FavoriteCategoryItem::query()
        .filter(FavoriteCategoryItem::category_id.eq(category.id))
        .get()
        .await?;
    for item in items {
        item.delete().await?;
    }
    category.delete().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `POST /api/v1/favorite-categories/{id}/items` — adds a favorite to a category.
///
/// # Errors
///
/// Returns a database error if lookups or inserts fail.
pub async fn add_item(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<CategoryItemRequest>,
) -> laravel::Result<Response> {
    let Some(category) = find_owned(user.id, id).await? else {
        return Ok(ApiError::not_found("Category not found.").into_response());
    };
    let Some(item_type) = normalize_item_type(&input.item_type) else {
        return Ok(ApiError::bad_request("item_type must be 'podcast' or 'episode'.").into_response());
    };
    if !is_favorite_item(user.id, item_type, input.item_id).await? {
        return Ok(ApiError::bad_request("Only favorites can be added to a category.").into_response());
    }
    let existing = FavoriteCategoryItem::first_where(
        FavoriteCategoryItem::category_id.eq(category.id)
            & FavoriteCategoryItem::item_type.eq(item_type)
            & FavoriteCategoryItem::item_id.eq(input.item_id),
    )
    .await?;
    if existing.is_none() {
        create!(FavoriteCategoryItem {
            category_id: category.id,
            item_type,
            item_id: input.item_id,
        })
        .await?;
    }
    Ok((StatusCode::CREATED, Json(json!({ "added": true }))).into_response())
}

/// `DELETE /api/v1/favorite-categories/{id}/items/{item_type}/{item_id}` — removes a member.
///
/// # Errors
///
/// Returns a database error if lookups or deletes fail.
pub async fn remove_item(
    Authenticated(user): Authenticated<User>,
    Params((id, item_type, item_id)): Params<(u64, String, u64)>,
) -> laravel::Result<Response> {
    let Some(category) = find_owned(user.id, id).await? else {
        return Ok(ApiError::not_found("Category not found.").into_response());
    };
    let Some(item_type) = normalize_item_type(&item_type) else {
        return Ok(ApiError::bad_request("item_type must be 'podcast' or 'episode'.").into_response());
    };
    if let Some(item) = FavoriteCategoryItem::first_where(
        FavoriteCategoryItem::category_id.eq(category.id)
            & FavoriteCategoryItem::item_type.eq(item_type)
            & FavoriteCategoryItem::item_id.eq(item_id),
    )
    .await?
    {
        item.delete().await?;
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Removes an item from all categories when the item is unfavorited.
pub async fn purge_item(user_id: u64, item_type: &str, item_id: u64) -> laravel::Result<()> {
    let categories = FavoriteCategory::query()
        .filter(FavoriteCategory::user_id.eq(user_id))
        .get()
        .await?;
    let ids: Vec<u64> = categories.into_iter().map(|category| category.id).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let items = FavoriteCategoryItem::query()
        .filter(
            FavoriteCategoryItem::category_id.is_in(ids)
                & FavoriteCategoryItem::item_type.eq(item_type)
                & FavoriteCategoryItem::item_id.eq(item_id),
        )
        .get()
        .await?;
    for item in items {
        item.delete().await?;
    }
    Ok(())
}
