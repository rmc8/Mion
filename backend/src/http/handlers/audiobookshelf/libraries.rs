use std::collections::HashMap;

use laravel::http::StatusCode;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::handlers::feeds;
use crate::models::{Episode, PlaybackPosition, Podcast};

use super::auth::{json_error, request_user, unauthorized};
use super::serialize::{item_json, library_json};
use super::{DEFAULT_LIMIT, LIBRARY_ID, MAX_LIMIT};

#[laravel::query]
pub struct LibraryQuery {
    pub page: Option<u64>,
    pub limit: Option<u64>,
    pub q: Option<String>,
}

#[laravel::query]
pub struct SearchQuery {
    pub q: Option<String>,
}

async fn accessible_podcasts(user_id: u64) -> laravel::Result<(Vec<u64>, HashMap<u64, Podcast>)> {
    let ids = crate::services::access::accessible_podcast_ids(user_id).await?;
    if ids.is_empty() {
        return Ok((ids, HashMap::new()));
    }
    let podcasts = Podcast::query()
        .filter(Podcast::id.is_in(ids.clone()))
        .get()
        .await?
        .into_iter()
        .map(|podcast| (podcast.id, podcast))
        .collect();
    Ok((ids, podcasts))
}

/// `GET /abs/api/libraries`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn libraries(request: Request) -> laravel::Result<Response> {
    let Some(_user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let library = library_json();
    Ok(Json(json!({
        "libraries": [library],
        "total": 1,
        "library": library
    }))
    .into_response())
}

/// `GET /abs/api/libraries/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn library(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(_user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    if id != LIBRARY_ID && id != "podcasts" {
        return Ok(json_error(StatusCode::NOT_FOUND, "Library not found"));
    }
    Ok(Json(library_json()).into_response())
}

/// `GET /abs/api/libraries/{id}/items`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn library_items(
    Params(id): Params<String>,
    Query(query): Query<LibraryQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    if id != LIBRARY_ID && id != "podcasts" {
        return Ok(json_error(StatusCode::NOT_FOUND, "Library not found"));
    }
    let page = query.page.unwrap_or(0);
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let offset = page.saturating_mul(limit);
    let term = query.q.as_deref().map(str::trim).filter(|value| !value.is_empty());

    let (podcast_ids, podcasts) = accessible_podcasts(user.id).await?;
    if podcast_ids.is_empty() {
        return Ok(Json(json!({
            "results": [],
            "total": 0,
            "page": page,
            "limit": limit,
            "libraryId": LIBRARY_ID
        }))
        .into_response());
    }

    let mut count_query = Episode::query().filter(Episode::podcast_id.is_in(podcast_ids.clone()));
    let mut list_query = Episode::query().filter(Episode::podcast_id.is_in(podcast_ids));
    if let Some(term) = term {
        count_query = count_query.filter(Episode::title.contains(term) | Episode::description_plain.contains(term));
        list_query = list_query.filter(Episode::title.contains(term) | Episode::description_plain.contains(term));
    }
    let total = count_query.count().await?;
    let episodes = list_query
        .order_by(Episode::published_at.desc())
        .order_by(Episode::id.desc())
        .limit(limit)
        .offset(offset)
        .get()
        .await?;
    let episode_ids: Vec<u64> = episodes.iter().map(|episode| episode.id).collect();
    let positions: HashMap<u64, PlaybackPosition> = if episode_ids.is_empty() {
        HashMap::new()
    } else {
        PlaybackPosition::query()
            .filter(PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::episode_id.is_in(episode_ids))
            .get()
            .await?
            .into_iter()
            .map(|position| (position.episode_id, position))
            .collect()
    };
    let results: Vec<Value> = episodes
        .iter()
        .map(|episode| item_json(episode, podcasts.get(&episode.podcast_id), positions.get(&episode.id)))
        .collect();

    let _ = feeds::request_origin(&request);
    Ok(Json(json!({
        "results": results,
        "total": total,
        "page": page,
        "limit": limit,
        "libraryId": LIBRARY_ID
    }))
    .into_response())
}

/// `GET /abs/api/libraries/{id}/authors`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn library_authors(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    if id != LIBRARY_ID && id != "podcasts" {
        return Ok(json_error(StatusCode::NOT_FOUND, "Library not found"));
    }
    let (_ids, podcasts) = accessible_podcasts(user.id).await?;
    let mut authors: HashMap<String, u64> = HashMap::new();
    for podcast in podcasts.values() {
        if let Some(author) = podcast
            .author
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            *authors.entry(author.to_string()).or_insert(0) += 1;
        }
    }
    let rows: Vec<Value> = authors
        .into_iter()
        .map(|(name, count)| json!({ "id": name, "name": name, "numBooks": count }))
        .collect();
    Ok(Json(json!({ "authors": rows, "total": rows.len() })).into_response())
}

/// `GET /abs/api/libraries/{id}/series`
///
/// Maps accessible Mion podcasts to Audiobookshelf series objects.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn library_series(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    if id != LIBRARY_ID && id != "podcasts" {
        return Ok(json_error(StatusCode::NOT_FOUND, "Library not found"));
    }
    let (podcast_ids, podcasts) = accessible_podcasts(user.id).await?;
    let mut episode_counts: HashMap<u64, u64> = HashMap::new();
    if !podcast_ids.is_empty() {
        for episode in Episode::query()
            .filter(Episode::podcast_id.is_in(podcast_ids.clone()))
            .get()
            .await?
        {
            *episode_counts.entry(episode.podcast_id).or_insert(0) += 1;
        }
    }
    let mut results = Vec::with_capacity(podcast_ids.len());
    for podcast_id in podcast_ids {
        let Some(podcast) = podcasts.get(&podcast_id) else {
            continue;
        };
        let episode_count = episode_counts.get(&podcast.id).copied().unwrap_or(0);
        let added_ms = podcast.created_at.as_second() * 1000;
        let updated_ms = podcast.updated_at.as_second() * 1000;
        results.push(json!({
            "id": format!("series-{}", podcast.id),
            "name": podcast.title,
            "description": podcast.description_plain,
            "addedAt": added_ms,
            "updatedAt": updated_ms,
            "numBooks": episode_count,
            "books": [],
        }));
    }
    let total = results.len();
    Ok(Json(json!({ "results": results, "total": total })).into_response())
}

/// `GET /abs/api/libraries/{id}/search`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn library_search(
    Params(id): Params<String>,
    Query(query): Query<SearchQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    if id != LIBRARY_ID && id != "podcasts" {
        return Ok(json_error(StatusCode::NOT_FOUND, "Library not found"));
    }
    let term = query.q.as_deref().map(str::trim).filter(|value| !value.is_empty());
    let (podcast_ids, podcasts) = accessible_podcasts(user.id).await?;
    let mut podcasts_out: Vec<Value> = Vec::new();
    let mut episodes_out: Vec<Value> = Vec::new();
    if let Some(term) = term
        && !podcast_ids.is_empty()
    {
        let matching: Vec<Podcast> = podcasts
            .values()
            .filter(|podcast| {
                podcast.title.to_lowercase().contains(&term.to_lowercase())
                    || podcast
                        .author
                        .as_deref()
                        .is_some_and(|author| author.to_lowercase().contains(&term.to_lowercase()))
            })
            .cloned()
            .collect();
        for podcast in &matching {
            let latest = Episode::query()
                .filter(Episode::podcast_id.eq(podcast.id))
                .order_by(Episode::published_at.desc())
                .order_by(Episode::id.desc())
                .limit(1)
                .get()
                .await?;
            if let Some(episode) = latest.first() {
                podcasts_out.push(json!({
                    "libraryItem": item_json(episode, Some(podcast), None)
                }));
            }
        }
        let episodes = Episode::query()
            .filter(
                Episode::podcast_id.is_in(podcast_ids)
                    & (Episode::title.contains(term) | Episode::description_plain.contains(term)),
            )
            .order_by(Episode::published_at.desc())
            .order_by(Episode::id.desc())
            .limit(20)
            .get()
            .await?;
        for episode in episodes {
            episodes_out.push(json!({
                "libraryItem": item_json(&episode, podcasts.get(&episode.podcast_id), None)
            }));
        }
    }
    Ok(Json(json!({
        "book": [],
        "podcast": podcasts_out,
        "authors": [],
        "series": [],
        "episodes": episodes_out,
        "genres": []
    }))
    .into_response())
}

fn parse_series_id(raw: &str) -> Option<u64> {
    raw.strip_prefix("series-").unwrap_or(raw).parse::<u64>().ok()
}

/// `GET /abs/api/series/{id}`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn series_detail(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(podcast_id) = parse_series_id(&id) else {
        return Ok(json_error(StatusCode::BAD_REQUEST, "Invalid series id"));
    };
    let (podcast_ids, podcasts) = accessible_podcasts(user.id).await?;
    if !podcast_ids.contains(&podcast_id) {
        return Ok(json_error(StatusCode::NOT_FOUND, "Series not found"));
    }
    let Some(podcast) = podcasts.get(&podcast_id) else {
        return Ok(json_error(StatusCode::NOT_FOUND, "Series not found"));
    };
    let episodes = Episode::query()
        .filter(Episode::podcast_id.eq(podcast_id))
        .order_by(Episode::published_at.desc())
        .order_by(Episode::id.desc())
        .limit(50)
        .get()
        .await?;
    let books: Vec<Value> = episodes.iter().map(|ep| item_json(ep, Some(podcast), None)).collect();
    let added_ms = podcast.created_at.as_second() * 1000;
    let updated_ms = podcast.updated_at.as_second() * 1000;
    Ok(Json(json!({
        "id": format!("series-{}", podcast.id),
        "name": podcast.title,
        "description": podcast.description_plain,
        "addedAt": added_ms,
        "updatedAt": updated_ms,
        "numBooks": books.len(),
        "books": books,
    }))
    .into_response())
}

/// `GET /abs/api/libraries/{id}/personalized`
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn library_personalized(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = request_user(&request).await? else {
        return Ok(unauthorized());
    };
    if id != LIBRARY_ID && id != "podcasts" {
        return Ok(json_error(StatusCode::NOT_FOUND, "Library not found"));
    }
    let (podcast_ids, podcasts) = accessible_podcasts(user.id).await?;
    if podcast_ids.is_empty() {
        return Ok(Json(json!([])).into_response());
    }
    let recent_episodes = Episode::query()
        .filter(Episode::podcast_id.is_in(podcast_ids))
        .order_by(Episode::published_at.desc())
        .order_by(Episode::id.desc())
        .limit(20)
        .get()
        .await?;
    let recently_added: Vec<Value> = recent_episodes
        .iter()
        .map(|ep| item_json(ep, podcasts.get(&ep.podcast_id), None))
        .collect();
    Ok(Json(json!([
        {
            "id": "recently-added",
            "label": "Recently Added",
            "labelStringKey": "LabelRecentlyAdded",
            "type": "podcast",
            "entities": recently_added,
            "total": recently_added.len()
        }
    ]))
    .into_response())
}
