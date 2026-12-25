use futures_util::StreamExt;
use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use crate::config::mion::Mion;
use crate::models::{Podcast, Subscription, User};
use crate::support::api_error::ApiError;

/// Lists subscribed podcasts whose HTTP feed URL has a working HTTPS counterpart.
///
/// # Errors
///
/// Returns a database error if subscription or podcast lookups fail.
pub async fn https_upgrades(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
) -> laravel::Result<Response> {
    let subscriptions = Subscription::query()
        .filter(Subscription::user_id.eq(user.id) & Subscription::deleted_at.is_null())
        .get()
        .await?;
    let podcast_ids: Vec<u64> = subscriptions.iter().map(|sub| sub.podcast_id).collect();
    if podcast_ids.is_empty() {
        return Ok(Json(json!({ "upgrades": [] })).into_response());
    }
    let allow_private = mion.allow_private_urls;
    let probes = Podcast::query()
        .filter(Podcast::id.is_in(podcast_ids))
        .get()
        .await?
        .into_iter()
        .filter(|podcast| podcast.rss_url.starts_with("http://"))
        .map(|podcast| async move {
            let https_url = crate::services::https_upgrade::probe_candidate(&podcast.rss_url, allow_private).await?;
            Some(json!({
                "podcast_id": podcast.id,
                "title": podcast.title,
                "http_url": podcast.rss_url,
                "https_url": https_url,
            }))
        });
    let upgrades: Vec<serde_json::Value> = futures_util::stream::iter(probes)
        .buffered(4)
        .filter_map(async |item| item)
        .collect()
        .await;
    Ok(Json(json!({ "upgrades": upgrades })).into_response())
}

/// Switches a subscribed podcast from its HTTP feed URL to the verified HTTPS candidate.
///
/// # Errors
///
/// Returns a database error if lookups or the update fail.
pub async fn upgrade_url(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    if !crate::services::access::can_access_podcast(user.id, id).await? {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    }
    if !user.can_subscribe() || !crate::services::access::is_subscribed(user.id, id).await? {
        return Ok(ApiError::forbidden("You do not have permission to upgrade this podcast.").into_response());
    }
    let Some(mut podcast) = Podcast::find(id).await? else {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    };
    let Some(https_url) =
        crate::services::https_upgrade::probe_candidate(&podcast.rss_url, mion.allow_private_urls).await
    else {
        return Ok(ApiError::new(
            StatusCode::BAD_REQUEST,
            "NO_HTTPS_UPGRADE",
            "No working HTTPS feed was found for this podcast.",
        )
        .into_response());
    };
    if let Some(existing) = Podcast::first_where(Podcast::rss_url.eq(&https_url)).await?
        && existing.id != podcast.id
    {
        return Ok(ApiError::new(
            StatusCode::CONFLICT,
            "PODCAST_ALREADY_EXISTS",
            "A podcast with this HTTPS feed URL already exists.",
        )
        .into_response());
    }
    update!(podcast {
        rss_url: &https_url,
        moved_to_url: None::<String>,
        etag: None::<String>,
        last_modified: None::<String>,
        next_fetch_at: None,
    })
    .await?;
    Ok(Json(podcast).into_response())
}
