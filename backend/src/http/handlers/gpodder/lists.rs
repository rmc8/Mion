use laravel::db;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::json;

use crate::models::{GpodderList, GpodderListItem, Podcast};
use crate::support::api_error::ApiError;

use super::auth::{authenticate_gpodder, unauthorized};
use super::{parse_body, read_body, strip_json_suffix};

#[derive(Debug, Deserialize, Default)]
struct CreateListPayload {
    #[serde(default)]
    title: String,
}

#[derive(Debug, Deserialize, Default)]
struct UpdateListPayload {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    podcasts: Option<Vec<String>>,
}

fn slugify(title: &str) -> String {
    let slug: String = title
        .trim()
        .to_lowercase()
        .chars()
        .map(|ch| if ch.is_alphanumeric() { ch } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if slug.is_empty() { "list".to_string() } else { slug }
}

async fn find_list(user_id: u64, raw_slug: &str) -> laravel::Result<Option<GpodderList>> {
    let slug = strip_json_suffix(raw_slug.trim());
    GpodderList::first_where(GpodderList::user_id.eq(user_id) & GpodderList::slug.eq(slug)).await
}

/// `POST /api/2/lists/{username}/create.json`
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn create_list(Params(_username): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(bytes) = read_body(request).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let payload = match parse_body::<CreateListPayload>(&bytes) {
        Ok(payload) => payload,
        Err(response) => return Ok(response),
    };
    let title = payload.title.trim().to_string();
    if title.is_empty() {
        return Ok(ApiError::bad_request("List title is required.").into_response());
    }
    let slug = slugify(&title);
    if GpodderList::first_where(GpodderList::user_id.eq(user.id) & GpodderList::slug.eq(&slug))
        .await?
        .is_some()
    {
        return Ok(ApiError::new(
            StatusCode::CONFLICT,
            "LIST_EXISTS",
            "A list with this title already exists.",
        )
        .into_response());
    }
    let list = create!(GpodderList {
        user_id: user.id,
        title,
        slug: slug.clone(),
    })
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "title": list.title,
            "slug": list.slug,
            "web": format!("/api/2/lists/{}/{}", user.email, list.slug),
        })),
    )
        .into_response())
}

/// `GET /api/2/lists/{username}.json`
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn get_lists(Params(_username): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    let lists = GpodderList::query()
        .filter(GpodderList::user_id.eq(user.id))
        .order_by(GpodderList::id.asc())
        .get()
        .await?;
    let items: Vec<serde_json::Value> = lists
        .into_iter()
        .map(|list| {
            json!({
                "title": list.title,
                "slug": list.slug,
                "web": format!("/api/2/lists/{}/{}", user.email, list.slug),
            })
        })
        .collect();
    Ok(Json(items).into_response())
}

/// `GET /api/2/lists/{username}/list/{slug}.json`
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn get_list(
    Params((_username, slug)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(list) = find_list(user.id, &slug).await? else {
        return Ok(ApiError::not_found("List not found.").into_response());
    };
    let entries = GpodderListItem::query()
        .filter(GpodderListItem::list_id.eq(list.id))
        .order_by(GpodderListItem::id.asc())
        .get()
        .await?;
    let podcasts: Vec<serde_json::Value> = entries
        .into_iter()
        .map(|item| {
            json!({
                "url": item.podcast_url,
                "title": item.title,
                "author": item.author,
            })
        })
        .collect();
    Ok(Json(json!({
        "title": list.title,
        "slug": list.slug,
        "podcasts": podcasts,
    }))
    .into_response())
}

/// `PUT /api/2/lists/{username}/list/{slug}.json`
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn update_list(
    Params((_username, slug)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(list) = find_list(user.id, &slug).await? else {
        return Ok(ApiError::not_found("List not found.").into_response());
    };
    let Ok(bytes) = read_body(request).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let payload = match parse_body::<UpdateListPayload>(&bytes) {
        Ok(payload) => payload,
        Err(response) => return Ok(response),
    };

    let title = payload
        .title
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let podcast_urls = payload.podcasts;
    let list_id = list.id;
    db::transaction(async |_| {
        if let Some(title) = title {
            let Some(mut current) = GpodderList::find(list_id).await? else {
                return Ok(());
            };
            update!(current { title }).await?;
        }
        if let Some(podcast_urls) = podcast_urls {
            let existing = GpodderListItem::query()
                .filter(GpodderListItem::list_id.eq(list_id))
                .get()
                .await?;
            for item in existing {
                item.delete().await?;
            }
            let mut seen = std::collections::HashSet::new();
            for raw_url in podcast_urls {
                let url = raw_url.trim().to_string();
                if url.is_empty() || !seen.insert(url.clone()) {
                    continue;
                }
                let podcast = Podcast::first_where(Podcast::rss_url.eq(&url)).await?;
                create!(GpodderListItem {
                    list_id,
                    podcast_url: url,
                    title: podcast
                        .as_ref()
                        .map_or_else(String::new, |podcast| podcast.title.clone()),
                    author: podcast.and_then(|podcast| podcast.author),
                })
                .await?;
            }
        }
        Ok(())
    })
    .await?;

    Ok(StatusCode::OK.into_response())
}

/// `DELETE /api/2/lists/{username}/list/{slug}.json`
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn delete_list(
    Params((_username, slug)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    let Some(list) = find_list(user.id, &slug).await? else {
        return Ok(ApiError::not_found("List not found.").into_response());
    };
    let items = GpodderListItem::query()
        .filter(GpodderListItem::list_id.eq(list.id))
        .get()
        .await?;
    db::transaction(async |_| {
        for item in items {
            item.delete().await?;
        }
        list.delete().await?;
        Ok(())
    })
    .await?;
    Ok(StatusCode::OK.into_response())
}
