use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::json;

use crate::models::GpodderChapter;
use crate::support::api_error::ApiError;

use super::auth::{authenticate_gpodder, unauthorized};
use super::{ChapterQuery, parse_body, read_body, resolve_accessible_episode};

#[derive(Debug, Deserialize, Default)]
struct ChaptersUpload {
    #[serde(default)]
    add: Vec<ChapterInput>,
    #[serde(default)]
    remove: Vec<ChapterInput>,
}

#[derive(Debug, Deserialize, Default)]
struct ChapterInput {
    #[serde(default)]
    podcast: String,
    #[serde(default)]
    episode: String,
    #[serde(default)]
    start: i64,
    #[serde(default)]
    end: i64,
    #[serde(default)]
    label: String,
    #[serde(default)]
    advertisement: bool,
}

/// `GET /api/2/chapters/{username}.json?podcast=X&episode=Y&since=T`
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn get_chapters(
    Params(_username): Params<String>,
    Query(query): Query<ChapterQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    let podcast_url = query.podcast.as_deref().map_or("", str::trim).to_string();
    let episode_url = query.episode.as_deref().map_or("", str::trim).to_string();
    if podcast_url.is_empty() || episode_url.is_empty() {
        return Ok(ApiError::bad_request("Query parameters 'podcast' and 'episode' are required.").into_response());
    }
    if resolve_accessible_episode(user.id, &podcast_url, &episode_url)
        .await?
        .is_none()
    {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    }

    let since = query.since.unwrap_or(0);
    let items: Vec<serde_json::Value> = GpodderChapter::query()
        .filter(
            GpodderChapter::user_id.eq(user.id)
                & GpodderChapter::podcast_url.eq(&podcast_url)
                & GpodderChapter::episode_url.eq(&episode_url),
        )
        .order_by(GpodderChapter::start_seconds.asc())
        .get()
        .await?
        .into_iter()
        .filter(|chapter| since <= 0 || chapter.updated_at.as_second() >= since)
        .map(|chapter| {
            json!({
                "start": chapter.start_seconds,
                "end": chapter.end_seconds,
                "label": chapter.label,
                "advertisement": chapter.advertisement,
            })
        })
        .collect();

    Ok(Json(json!({
        "chapters": items,
        "timestamp": chrono::Utc::now().timestamp(),
    }))
    .into_response())
}

/// `POST /api/2/chapters/{username}.json`
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn post_chapters(Params(_username): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };
    let Ok(bytes) = read_body(request).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let payload = match parse_body::<ChaptersUpload>(&bytes) {
        Ok(payload) => payload,
        Err(response) => return Ok(response),
    };

    let user_id = user.id;
    let add = payload.add;
    let remove = payload.remove;
    db::transaction(async |_| {
        for input in add {
            let podcast_url = input.podcast.trim().to_string();
            let episode_url = input.episode.trim().to_string();
            if resolve_accessible_episode(user_id, &podcast_url, &episode_url)
                .await?
                .is_none()
            {
                continue;
            }
            let existing = GpodderChapter::first_where(
                GpodderChapter::user_id.eq(user_id)
                    & GpodderChapter::podcast_url.eq(&podcast_url)
                    & GpodderChapter::episode_url.eq(&episode_url)
                    & GpodderChapter::start_seconds.eq(input.start)
                    & GpodderChapter::end_seconds.eq(input.end),
            )
            .await?;
            match existing {
                Some(mut chapter) => {
                    update!(chapter {
                        label: input.label,
                        advertisement: input.advertisement
                    })
                    .await?;
                }
                None => {
                    create!(GpodderChapter {
                        user_id,
                        podcast_url,
                        episode_url,
                        start_seconds: input.start,
                        end_seconds: input.end,
                        label: input.label,
                        advertisement: input.advertisement,
                    })
                    .await?;
                }
            }
        }

        for input in remove {
            let podcast_url = input.podcast.trim();
            let episode_url = input.episode.trim();
            if resolve_accessible_episode(user_id, podcast_url, episode_url)
                .await?
                .is_none()
            {
                continue;
            }
            if let Some(chapter) = GpodderChapter::first_where(
                GpodderChapter::user_id.eq(user_id)
                    & GpodderChapter::podcast_url.eq(podcast_url)
                    & GpodderChapter::episode_url.eq(episode_url)
                    & GpodderChapter::start_seconds.eq(input.start)
                    & GpodderChapter::end_seconds.eq(input.end),
            )
            .await?
            {
                chapter.delete().await?;
            }
        }
        Ok(())
    })
    .await?;

    Ok(Json(json!({ "timestamp": chrono::Utc::now().timestamp() })).into_response())
}
