use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::config::mion::Mion;
use crate::http::handlers::media;
use crate::models::{StashItem, User};
use crate::services::stash;
use crate::support::api_error::ApiError;
use crate::support::ssrf;

#[laravel::input]
#[validate(authenticated)]
pub struct CreateStashRequest {
    pub url: String,
    pub title: Option<String>,
}

fn item_payload(item: &StashItem) -> serde_json::Value {
    json!({
        "id": item.id,
        "url": item.url,
        "title": item.title,
        "status": item.status,
        "error": item.error,
        "file_size_bytes": item.file_size_bytes,
        "mime_type": item.mime_type,
        "has_media": item.local_path.is_some(),
        "created_at": item.created_at,
        "updated_at": item.updated_at,
    })
}

fn title_for(input: &CreateStashRequest) -> String {
    input
        .title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map_or_else(
            || stash::suggest_title(&input.url),
            |value| value.chars().take(200).collect(),
        )
}

async fn attempt_download(item: &mut StashItem, mion: &Mion) {
    match stash::download_item(item, mion).await {
        Ok(downloaded) => {
            if let Err(err) = update!(item {
                status: "completed",
                error: None::<String>,
                local_path: Some(downloaded.local_path.as_str()),
                file_size_bytes: downloaded.file_size_bytes,
                mime_type: downloaded.mime_type.as_deref(),
            })
            .await
            {
                tracing::warn!(error = %err, item_id = item.id, "Failed to store stash completion");
            }
        }
        Err(err) => {
            let message = err.to_string();
            if let Err(update_err) = update!(item {
                status: "failed",
                error: Some(message.as_str()),
            })
            .await
            {
                tracing::warn!(error = %update_err, item_id = item.id, "Failed to store stash failure");
            }
        }
    }
}

/// `GET /api/v1/stash` — the current user's stashed links.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Vec<serde_json::Value>>> {
    let items = StashItem::query()
        .filter(StashItem::user_id.eq(user.id))
        .order_by(StashItem::created_at.desc())
        .order_by(StashItem::id.desc())
        .get()
        .await?;
    Ok(Json(items.iter().map(item_payload).collect()))
}

/// `POST /api/v1/stash` — save a URL for later and try to fetch its audio immediately.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Valid(input): Valid<CreateStashRequest>,
) -> laravel::Result<Response> {
    let raw_url = input.url.trim();
    let parsed = match url::Url::parse(raw_url) {
        Ok(url) if matches!(url.scheme(), "http" | "https") => url,
        _ => return Ok(ApiError::bad_request("url must be an http or https URL.").into_response()),
    };
    if let Err(err) = ssrf::validate_outbound_url(parsed.as_str(), mion.allow_private_urls).await {
        return Ok(ApiError::bad_request(format!("URL is not allowed: {err}")).into_response());
    }

    let title = title_for(&CreateStashRequest {
        url: raw_url.to_string(),
        title: input.title,
    });
    let mut item = create!(StashItem {
        user_id: user.id,
        url: parsed.as_str(),
        title: &title,
    })
    .await?;
    attempt_download(&mut item, &mion).await;
    Ok((StatusCode::CREATED, Json(item_payload(&item))).into_response())
}

/// `POST /api/v1/stash/{id}/retry` — retry a failed stash download.
pub async fn retry(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    let Some(mut item) = StashItem::first_where(StashItem::id.eq(id) & StashItem::user_id.eq(user.id)).await? else {
        return Ok(ApiError::not_found("Stash item not found.").into_response());
    };
    if item.local_path.is_some() {
        return Ok(ApiError::bad_request("Stash item already has media.").into_response());
    }
    update!(item {
        status: "pending",
        error: None::<String>,
    })
    .await?;
    attempt_download(&mut item, &mion).await;
    Ok(Json(item_payload(&item)).into_response())
}

/// `DELETE /api/v1/stash/{id}` — remove a stash item and its downloaded media.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    let Some(item) = StashItem::first_where(StashItem::id.eq(id) & StashItem::user_id.eq(user.id)).await? else {
        return Ok(ApiError::not_found("Stash item not found.").into_response());
    };
    if let Some(local_path) = item.local_path.as_deref() {
        let base_path = laravel::config().app.base_path.clone();
        if let Ok(storage) = crate::support::media_storage::MediaStorage::from_config(&mion, &base_path)
            && let Err(err) = storage.delete(local_path).await
        {
            tracing::warn!(error = %err, path = local_path, "Failed to delete stash object");
        }
    }
    item.delete().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `GET /api/v1/stash/{id}/media` — stream a completed stash item's media.
pub async fn media_stream(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(item) = StashItem::first_where(StashItem::id.eq(id) & StashItem::user_id.eq(user.id)).await? else {
        return Ok(ApiError::not_found("Stash item not found.").into_response());
    };
    let Some(local_path) = item.local_path.as_deref() else {
        return Ok(ApiError::not_found("Stash media not found.").into_response());
    };
    let content_type = item.mime_type.as_deref().unwrap_or("audio/mpeg");
    media::serve_stored_media(&mion, local_path, content_type, &request).await
}
