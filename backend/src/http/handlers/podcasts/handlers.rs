use std::collections::{HashMap, HashSet};

use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::config::mion::Mion;
use crate::models::{
    AUTO_QUEUE_APPEND, AUTO_QUEUE_NONE, AUTO_QUEUE_PLAY_NEXT, Episode, FavoritePodcast, PlaybackPosition, Podcast,
    PodcastTag, Subscription, Tag, User,
};
use crate::services::rss::{self, FeedError, FetchOutcome};
use crate::support::api_error::ApiError;

use super::sync::{
    RefreshResult, StaleRefreshOutcome, active_subscription, create_podcast_from_feed, decode_json_list,
    ensure_podcast_setting, ensure_subscription, notify_and_auto_queue, refresh_podcast_record, refresh_stale_podcast,
};
use super::{
    CreatePodcastRequest, RefreshQuery, UpdatePodcastMetadataRequest, UpdatePodcastSettingsRequest,
    UpdateSharingRequest,
};

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Vec<serde_json::Value>>> {
    let podcast_ids: Vec<u64> = crate::services::access::accessible_podcast_ids(user.id).await?;
    if podcast_ids.is_empty() {
        return Ok(Json(Vec::new()));
    }

    let subscribed_ids: HashSet<u64> = Subscription::query()
        .filter(Subscription::user_id.eq(user.id) & Subscription::deleted_at.is_null())
        .get()
        .await?
        .into_iter()
        .map(|sub| sub.podcast_id)
        .collect();

    let podcasts = Podcast::query()
        .filter(Podcast::id.is_in(podcast_ids.clone()))
        .order_by(Podcast::title.asc())
        .get()
        .await?;

    let user_tags: HashMap<u64, Tag> = Tag::query()
        .filter(Tag::user_id.eq(user.id))
        .get()
        .await?
        .into_iter()
        .map(|tag| (tag.id, tag))
        .collect();

    let mut tags_by_podcast: HashMap<u64, Vec<&Tag>> = HashMap::new();
    if !user_tags.is_empty() {
        let links = PodcastTag::query()
            .filter(PodcastTag::podcast_id.is_in(podcast_ids.clone()))
            .get()
            .await?;

        for link in links {
            if let Some(tag) = user_tags.get(&link.tag_id) {
                tags_by_podcast.entry(link.podcast_id).or_default().push(tag);
            }
        }
    }

    let favorite_ids: HashSet<u64> = FavoritePodcast::query()
        .filter(FavoritePodcast::user_id.eq(user.id))
        .get()
        .await?
        .into_iter()
        .map(|fav| fav.podcast_id)
        .collect();

    let completed_episode_ids: HashSet<u64> = PlaybackPosition::query()
        .filter(PlaybackPosition::user_id.eq(user.id) & PlaybackPosition::completed.eq(true))
        .get()
        .await?
        .into_iter()
        .map(|position| position.episode_id)
        .collect();
    let mut episodes_by_podcast: HashMap<u64, Vec<u64>> = HashMap::new();
    for episode in Episode::query()
        .filter(Episode::podcast_id.is_in(podcast_ids.clone()))
        .get()
        .await?
    {
        episodes_by_podcast
            .entry(episode.podcast_id)
            .or_default()
            .push(episode.id);
    }

    let payload = podcasts
        .into_iter()
        .map(|podcast| {
            let categories: Vec<String> = podcast
                .categories
                .as_deref()
                .and_then(|raw| serde_json::from_str(raw).ok())
                .unwrap_or_default();
            let mut tags = tags_by_podcast.remove(&podcast.id).unwrap_or_default();
            tags.sort_by(|a, b| a.name.cmp(&b.name));
            let is_favorited = favorite_ids.contains(&podcast.id);
            let is_shared = podcast.is_shared;
            let has_unplayed = episodes_by_podcast
                .get(&podcast.id)
                .is_some_and(|ids| ids.iter().any(|id| !completed_episode_ids.contains(id)));

            json!({
                "id": podcast.id,
                "rss_url": podcast.rss_url,
                "title": podcast.title,
                "author": podcast.author,
                "description_plain": podcast.description_plain,
                "categories": categories,
                "tags": tags,
                "is_favorited": is_favorited,
                "is_shared": is_shared,
                "is_local": podcast.is_local,
                "subscribed": subscribed_ids.contains(&podcast.id),
                "image_url": podcast.image_url,
                "language": podcast.language,
                "consecutive_failures": podcast.consecutive_failures,
                "last_error": podcast.last_error,
                "last_fetched_at": podcast.last_fetched_at,
                "processing_mode": podcast.processing_mode,
                "processed_feed_only": podcast.processed_feed_only,
                "skip_segments_enabled": podcast.skip_segments_enabled,
                "has_unplayed": has_unplayed,
            })
        })
        .collect();

    Ok(Json(payload))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Valid(input): Valid<CreatePodcastRequest>,
) -> laravel::Result<Response> {
    let rss_url = input.rss_url.trim();
    if rss_url.is_empty() {
        return Ok(ApiError::bad_request("rss_url must not be empty.").into_response());
    }
    if !user.can_subscribe() {
        return Ok(ApiError::forbidden("Guest accounts cannot subscribe to podcasts.").into_response());
    }
    if let Some(video_id) = crate::services::youtube::single_video_id(rss_url) {
        let watch_url = format!("https://www.youtube.com/watch?v={video_id}");
        let existing = Podcast::first_where(Podcast::rss_url.eq(&watch_url)).await?;
        let podcast = if let Some(podcast) = existing {
            podcast
        } else {
            let title = format!("YouTube video {video_id}");
            let image_url = format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg");
            let podcast = create!(Podcast {
                rss_url: &watch_url,
                title: &title,
                website_url: Some(watch_url.as_str()),
                image_url: Some(image_url.as_str()),
                youtube_single_video_id: Some(video_id.as_str()),
                last_fetched_at: Some(laravel::now()),
            })
            .await?;
            let _ = create!(Episode {
                podcast_id: podcast.id,
                guid: format!("yt:video:{video_id}"),
                title: &title,
                audio_url: &watch_url,
                media_type: Some("video/youtube"),
                image_url: Some(image_url.as_str()),
                published_at: Some(laravel::now()),
            })
            .await;
            podcast
        };
        ensure_subscription(user.id, podcast.id).await?;
        ensure_podcast_setting(user.id, podcast.id).await?;
        return Ok((StatusCode::CREATED, Json(podcast)).into_response());
    }
    let resolved_url = match crate::services::apple_podcasts::resolve_url(rss_url, mion.allow_private_urls).await {
        Ok(url) => url,
        Err(message) => return Ok(ApiError::bad_request(message).into_response()),
    };
    let rss_url = resolved_url.as_str();
    if let Some(source_url) = crate::services::ytdlp_sources::normalize_source_url(rss_url) {
        if !mion.ytdlp_enabled {
            return Ok(ApiError::new(
                StatusCode::BAD_REQUEST,
                "YTDLP_DISABLED",
                "Twitch/Dailymotion subscriptions require YTDLP_ENABLED=true and yt-dlp on the host.",
            )
            .into_response());
        }
        return match super::sync::subscribe_source_for_user(user.id, &source_url, &mion).await? {
            Ok((podcast, _)) => Ok((StatusCode::CREATED, Json(podcast)).into_response()),
            Err(message) => Ok(ApiError::new(StatusCode::BAD_GATEWAY, "YTDLP_SOURCE_FAILED", message).into_response()),
        };
    }

    let existing = Podcast::first_where(Podcast::rss_url.eq(rss_url)).await?;
    let podcast = if let Some(podcast) = existing {
        podcast
    } else {
        let fetched = match rss::fetch_feed(rss_url, None, None, mion.allow_private_urls).await {
            Ok(FetchOutcome::Fetched {
                feed,
                final_url,
                moved_to_url,
                etag,
                last_modified,
            }) => (feed, final_url, moved_to_url, etag, last_modified),
            Ok(FetchOutcome::NotModified) => {
                return Ok(ApiError::bad_request("Feed unexpectedly returned 304 Not Modified.").into_response());
            }
            Err(err) => return Ok(map_feed_error(err).into_response()),
        };

        let (feed, final_url, moved_to_url, etag, last_modified) = fetched;
        create_podcast_from_feed(
            &feed,
            &final_url,
            moved_to_url.as_deref(),
            etag.as_deref(),
            last_modified.as_deref(),
            mion.allow_private_urls,
        )
        .await?
    };

    ensure_subscription(user.id, podcast.id).await?;
    ensure_podcast_setting(user.id, podcast.id).await?;

    Ok((StatusCode::CREATED, Json(podcast)).into_response())
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    if !crate::services::access::can_access_podcast(user.id, id).await? {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    }

    let Some(mut podcast) = Podcast::find(id).await? else {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    };
    let mut refreshing = false;
    match refresh_stale_podcast(&mion, &mut podcast).await {
        Ok(StaleRefreshOutcome::Skipped) => {}
        Ok(StaleRefreshOutcome::Refreshed { added_episode_ids }) => {
            if let Err(err) = notify_and_auto_queue(&mion, &podcast, &added_episode_ids).await {
                tracing::warn!(podcast_id = id, error = %err, "failed to apply new episode side effects");
            }
            if let Some(updated) = Podcast::find(id).await? {
                podcast = updated;
            }
        }
        Ok(StaleRefreshOutcome::InProgress) => refreshing = true,
        Err(err) => {
            tracing::warn!(podcast_id = id, error = %err, "stale podcast refresh failed");
        }
    }
    let is_subscribed = crate::services::access::is_subscribed(user.id, id).await?;

    let settings = ensure_podcast_setting(user.id, id).await?;
    let is_favorited =
        FavoritePodcast::first_where(FavoritePodcast::user_id.eq(user.id) & FavoritePodcast::podcast_id.eq(id))
            .await?
            .is_some();

    let mut podcast_value = serde_json::to_value(&podcast).unwrap_or_else(|_| json!({}));
    if let Some(obj) = podcast_value.as_object_mut() {
        if let Some(raw_desc) = podcast.description.as_deref() {
            obj.insert("description_plain".to_string(), json!(rss::strip_html_tags(raw_desc)));
        }
        obj.insert("is_shared".to_string(), json!(podcast.is_shared));
        obj.insert("subscribed".to_string(), json!(is_subscribed));
        obj.insert("persons".to_string(), decode_json_list(podcast.persons.as_deref()));
        obj.insert("funding".to_string(), decode_json_list(podcast.funding.as_deref()));
        obj.insert(
            "live_items".to_string(),
            decode_json_list(podcast.live_items.as_deref()),
        );
        obj.insert(
            "value".to_string(),
            podcast
                .value
                .as_deref()
                .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
                .unwrap_or(serde_json::Value::Null),
        );
    }

    Ok(Json(json!({
        "podcast": podcast_value,
        "settings": settings,
        "is_favorited": is_favorited,
        "refreshing": refreshing,
    }))
    .into_response())
}

pub async fn update_settings(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<UpdatePodcastSettingsRequest>,
) -> laravel::Result<Response> {
    if !crate::services::access::can_access_podcast(user.id, id).await? {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    }

    if let Some(mode) = input.auto_queue_mode.as_deref()
        && !matches!(mode, AUTO_QUEUE_NONE | AUTO_QUEUE_PLAY_NEXT | AUTO_QUEUE_APPEND)
    {
        return Ok(ApiError::bad_request("auto_queue_mode must be 'none', 'play_next', or 'append'.").into_response());
    }

    if let Some(speed) = input.playback_speed
        && !(0.5..=3.0).contains(&speed)
    {
        return Ok(ApiError::bad_request("playback_speed must be between 0.5 and 3.0.").into_response());
    }

    let mut setting = ensure_podcast_setting(user.id, id).await?;
    let auto_download = input.auto_download.unwrap_or(setting.auto_download);
    let auto_queue_mode = input.auto_queue_mode.unwrap_or_else(|| setting.auto_queue_mode.clone());
    let auto_cleanup_days = input.auto_cleanup_days.or(setting.auto_cleanup_days);
    let keep_latest = input.keep_latest.or(setting.keep_latest);
    let min_duration_seconds = input.min_duration_seconds.or(setting.min_duration_seconds);
    let max_duration_seconds = input.max_duration_seconds.or(setting.max_duration_seconds);
    let exclude_keywords = input
        .exclude_keywords
        .map(|value| value.trim().to_string())
        .or_else(|| setting.exclude_keywords.clone());
    let playback_speed = input.playback_speed.unwrap_or(setting.playback_speed);
    let skip_intro_seconds = input.skip_intro_seconds.unwrap_or(setting.skip_intro_seconds).max(0);
    let skip_outro_seconds = input.skip_outro_seconds.unwrap_or(setting.skip_outro_seconds).max(0);
    let resume_rewind_seconds = input
        .resume_rewind_seconds
        .unwrap_or(setting.resume_rewind_seconds)
        .clamp(0, 60);

    update!(setting {
        auto_download,
        auto_queue_mode,
        auto_cleanup_days,
        keep_latest,
        min_duration_seconds,
        max_duration_seconds,
        exclude_keywords,
        playback_speed,
        skip_intro_seconds,
        skip_outro_seconds,
        resume_rewind_seconds,
    })
    .await?;

    Ok(Json(setting).into_response())
}

pub async fn update_sharing(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<UpdateSharingRequest>,
) -> laravel::Result<Response> {
    if !user.can_manage_library() {
        return Ok(ApiError::forbidden("Library manager privileges are required.").into_response());
    }
    let Some(mut podcast) = Podcast::find(id).await? else {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    };
    update!(podcast {
        is_shared: input.shared
    })
    .await?;
    Ok(Json(json!({
        "id": podcast.id,
        "is_shared": podcast.is_shared,
    }))
    .into_response())
}

fn valid_image_url(raw: &str) -> bool {
    matches!(url::Url::parse(raw), Ok(url) if matches!(url.scheme(), "http" | "https"))
}

pub async fn update_metadata(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<UpdatePodcastMetadataRequest>,
) -> laravel::Result<Response> {
    if !user.can_manage_library() {
        return Ok(ApiError::forbidden("Library manager privileges are required.").into_response());
    }
    let Some(mut podcast) = Podcast::find(id).await? else {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    };
    if let Some(raw) = input.title {
        let value = raw.trim();
        if value.is_empty() {
            return Ok(ApiError::bad_request("Title must not be empty.").into_response());
        }
        update!(podcast {
            title: value,
            title_overridden: true,
        })
        .await?;
    }
    if let Some(raw) = input.author {
        let value = raw.trim();
        let author = if value.is_empty() {
            None
        } else {
            Some(value.to_string())
        };
        update!(podcast {
            author: author.as_deref(),
            author_overridden: true,
        })
        .await?;
    }
    if let Some(raw) = input.description_plain {
        let value = raw.trim();
        let description = if value.is_empty() {
            None
        } else {
            Some(value.to_string())
        };
        update!(podcast {
            description: None::<String>,
            description_plain: description.as_deref(),
            description_overridden: true,
        })
        .await?;
    }
    if let Some(raw) = input.image_url {
        let value = raw.trim();
        let image_url = if value.is_empty() {
            None
        } else {
            if !valid_image_url(value) {
                return Ok(ApiError::bad_request("image_url must be an http or https URL.").into_response());
            }
            Some(value.to_string())
        };
        update!(podcast {
            image_url: image_url.as_deref(),
            image_url_overridden: true,
            cached_image_path: None::<String>,
        })
        .await?;
    }
    Ok(Json(json!({ "status": "updated" })).into_response())
}

pub async fn reset_metadata(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
) -> laravel::Result<Response> {
    if !user.can_manage_library() {
        return Ok(ApiError::forbidden("Library manager privileges are required.").into_response());
    }
    let Some(mut podcast) = Podcast::find(id).await? else {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    };
    update!(podcast {
        title_overridden: false,
        author_overridden: false,
        description_overridden: false,
        image_url_overridden: false,
    })
    .await?;
    let refreshed = match refresh_podcast_record(&mut podcast, &mion, false).await? {
        RefreshResult::NotModified | RefreshResult::Updated { .. } => true,
        RefreshResult::Failed(_) => false,
    };
    Ok(Json(json!({ "status": "reset", "refreshed": refreshed })).into_response())
}

pub async fn refresh(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
    Query(query): Query<RefreshQuery>,
) -> laravel::Result<Response> {
    if !crate::services::access::can_access_podcast(user.id, id).await? {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    }
    if !user.can_manage_library() && !crate::services::access::is_subscribed(user.id, id).await? {
        return Ok(ApiError::forbidden("You do not have permission to refresh this podcast.").into_response());
    }

    let Some(mut podcast) = Podcast::find(id).await? else {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    };
    if podcast.is_local {
        return Ok(ApiError::bad_request("Local podcasts are not refreshed from a feed.").into_response());
    }

    match refresh_podcast_record(&mut podcast, &mion, query.force.unwrap_or(false)).await? {
        RefreshResult::NotModified => {
            Ok(Json(json!({ "status": "not_modified", "added_episodes": 0 })).into_response())
        }
        RefreshResult::Updated {
            added_episodes,
            added_episode_ids,
        } => {
            notify_and_auto_queue(&mion, &podcast, &added_episode_ids).await?;
            Ok(Json(json!({ "status": "updated", "added_episodes": added_episodes })).into_response())
        }
        RefreshResult::Failed(err) => Ok(map_feed_error(err).into_response()),
    }
}

pub async fn unsubscribe(
    Authenticated(user): Authenticated<User>,
    Params(podcast_id): Params<u64>,
) -> laravel::Result<Response> {
    let Some(mut sub) = active_subscription(user.id, podcast_id).await? else {
        return Ok(ApiError::not_found("Subscription not found.").into_response());
    };

    update!(sub {
        deleted_at: laravel::now()
    })
    .await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

fn map_feed_error(err: FeedError) -> ApiError {
    match err {
        FeedError::Ssrf(_) => ApiError::bad_request(err.to_string()),
        FeedError::Parse(_) | FeedError::TooManyRedirects => {
            ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "INVALID_FEED", err.to_string())
        }
        FeedError::HttpStatus(_)
        | FeedError::Request(_)
        | FeedError::MissingRedirectLocation
        | FeedError::ResponseTooLarge => ApiError::new(StatusCode::BAD_GATEWAY, "FEED_FETCH_FAILED", err.to_string()),
        FeedError::Source(_) => ApiError::new(StatusCode::BAD_GATEWAY, "SOURCE_FETCH_FAILED", err.to_string()),
        FeedError::ClientBuild(_) => {
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR", err.to_string())
        }
    }
}
