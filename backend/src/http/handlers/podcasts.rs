use std::collections::{HashMap, HashSet};

use laravel::config::Section;
use laravel::db;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::config::mion::Mion;
use crate::models::{
    AUTO_QUEUE_APPEND, AUTO_QUEUE_NONE, AUTO_QUEUE_PLAY_NEXT, Episode, FavoritePodcast, Podcast, PodcastSetting,
    PodcastTag, Subscription, Tag, User,
};
use crate::services::rss::{self, FeedError, FetchOutcome, ParsedEpisode, ParsedFeed};
use crate::support::api_error::ApiError;

#[laravel::input]
#[validate(authenticated)]
pub struct CreatePodcastRequest {
    #[validate(required, max_length(2048))]
    pub rss_url: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateSharingRequest {
    pub shared: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdatePodcastMetadataRequest {
    pub title: Option<String>,
    pub author: Option<String>,
    pub description_plain: Option<String>,
    pub image_url: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdatePodcastSettingsRequest {
    pub auto_download: Option<bool>,
    pub auto_queue_mode: Option<String>,
    pub auto_cleanup_days: Option<i64>,
    pub keep_latest: Option<i64>,
    pub min_duration_seconds: Option<i64>,
    pub max_duration_seconds: Option<i64>,
    pub exclude_keywords: Option<String>,
    pub playback_speed: Option<f64>,
    pub skip_intro_seconds: Option<i64>,
    pub skip_outro_seconds: Option<i64>,
    pub resume_rewind_seconds: Option<i64>,
}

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
            .filter(PodcastTag::podcast_id.is_in(podcast_ids))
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
    let resolved_url = match crate::services::youtube::resolve_feed_url(rss_url, mion.allow_private_urls).await {
        Ok(url) => url,
        Err(message) => return Ok(ApiError::bad_request(message).into_response()),
    };
    let rss_url = resolved_url.as_str();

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
        let stored_url = moved_to_url.as_deref().unwrap_or(&final_url);
        let categories = encode_categories(&feed.categories);

        let persons = encode_list(&feed.persons);
        let funding = encode_list(&feed.funding);
        let value = encode_optional(&feed.value);
        let live_items = encode_list(&feed.live_items);
        db::transaction(async |_| {
            let podcast = create!(Podcast {
                rss_url: stored_url,
                title: &feed.title,
                author: feed.author.as_deref(),
                description: feed.description.as_deref(),
                description_plain: feed.description_plain.as_deref(),
                categories: categories.as_deref(),
                website_url: feed.website_url.as_deref(),
                image_url: feed.image_url.as_deref(),
                persons: persons.as_deref(),
                funding: funding.as_deref(),
                value: value.as_deref(),
                live_items: live_items.as_deref(),
                language: feed.language.as_deref(),
                explicit: feed.explicit,
                is_shared: false,
                moved_to_url: moved_to_url.as_deref(),
                etag: etag.as_deref(),
                last_modified: last_modified.as_deref(),
                last_fetched_at: laravel::now(),
            })
            .await?;

            upsert_episodes(podcast.id, &feed).await?;
            Ok(podcast)
        })
        .await?
    };

    ensure_subscription(user.id, podcast.id).await?;
    ensure_podcast_setting(user.id, podcast.id).await?;

    Ok((StatusCode::CREATED, Json(podcast)).into_response())
}

pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    if !crate::services::access::can_access_podcast(user.id, id).await? {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    }

    let Some(podcast) = Podcast::find(id).await? else {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    };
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
    let refreshed = match refresh_podcast_record(&mut podcast, mion.allow_private_urls).await? {
        RefreshResult::NotModified | RefreshResult::Updated { .. } => true,
        RefreshResult::Failed(_) => false,
    };
    Ok(Json(json!({ "status": "reset", "refreshed": refreshed })).into_response())
}

pub(crate) enum RefreshResult {
    NotModified,
    Updated { added_episodes: usize },
    Failed(FeedError),
}

pub(crate) async fn subscribe_url_for_user(
    user_id: u64,
    rss_url: &str,
    allow_private_urls: bool,
) -> laravel::Result<Result<(Podcast, bool), FeedError>> {
    let existing = Podcast::first_where(Podcast::rss_url.eq(rss_url)).await?;
    let (podcast, created) = if let Some(podcast) = existing {
        (podcast, false)
    } else {
        let fetched = match rss::fetch_feed(rss_url, None, None, allow_private_urls).await {
            Ok(FetchOutcome::Fetched {
                feed,
                final_url,
                moved_to_url,
                etag,
                last_modified,
            }) => (feed, final_url, moved_to_url, etag, last_modified),
            Ok(FetchOutcome::NotModified) => {
                return Ok(Err(FeedError::Parse("unexpected 304 Not Modified".to_string())));
            }
            Err(err) => return Ok(Err(err)),
        };

        let (feed, final_url, moved_to_url, etag, last_modified) = fetched;
        let stored_url = moved_to_url.as_deref().unwrap_or(&final_url);
        let categories = encode_categories(&feed.categories);

        let persons = encode_list(&feed.persons);
        let funding = encode_list(&feed.funding);
        let value = encode_optional(&feed.value);
        let live_items = encode_list(&feed.live_items);
        let podcast = db::transaction(async |_| {
            let podcast = create!(Podcast {
                rss_url: stored_url,
                title: &feed.title,
                author: feed.author.as_deref(),
                description: feed.description.as_deref(),
                description_plain: feed.description_plain.as_deref(),
                categories: categories.as_deref(),
                website_url: feed.website_url.as_deref(),
                image_url: feed.image_url.as_deref(),
                persons: persons.as_deref(),
                funding: funding.as_deref(),
                value: value.as_deref(),
                live_items: live_items.as_deref(),
                language: feed.language.as_deref(),
                explicit: feed.explicit,
                is_shared: false,
                moved_to_url: moved_to_url.as_deref(),
                etag: etag.as_deref(),
                last_modified: last_modified.as_deref(),
                last_fetched_at: laravel::now(),
            })
            .await?;

            upsert_episodes(podcast.id, &feed).await?;
            Ok(podcast)
        })
        .await?;

        (podcast, true)
    };

    ensure_subscription(user_id, podcast.id).await?;
    ensure_podcast_setting(user_id, podcast.id).await?;

    Ok(Ok((podcast, created)))
}

pub(crate) async fn refresh_podcast_record(
    podcast: &mut Podcast,
    allow_private_urls: bool,
) -> laravel::Result<RefreshResult> {
    let outcome = rss::fetch_feed(
        &podcast.rss_url,
        podcast.etag.as_deref(),
        podcast.last_modified.as_deref(),
        allow_private_urls,
    )
    .await;

    match outcome {
        Ok(FetchOutcome::NotModified) => {
            update!(podcast {
                last_fetched_at: laravel::now(),
                consecutive_failures: 0_i64,
                last_error: None::<String>,
            })
            .await?;

            Ok(RefreshResult::NotModified)
        }
        Ok(FetchOutcome::Fetched {
            feed,
            moved_to_url,
            etag,
            last_modified,
            ..
        }) => {
            let added = db::transaction(async |_| {
                let added = upsert_episodes(podcast.id, &feed).await?;
                let categories = encode_categories(&feed.categories);
                let title = if podcast.title_overridden {
                    podcast.title.clone()
                } else {
                    feed.title.clone()
                };
                let author = if podcast.author_overridden {
                    podcast.author.clone()
                } else {
                    feed.author.clone()
                };
                let description = if podcast.description_overridden {
                    podcast.description.clone()
                } else {
                    feed.description.clone()
                };
                let description_plain = if podcast.description_overridden {
                    podcast.description_plain.clone()
                } else {
                    feed.description_plain.clone()
                };
                let image_url = if podcast.image_url_overridden {
                    podcast.image_url.clone()
                } else {
                    feed.image_url.clone()
                };

                let p2_persons = encode_list(&feed.persons);
                let p2_funding = encode_list(&feed.funding);
                let p2_value = encode_optional(&feed.value);
                let p2_live_items = encode_list(&feed.live_items);
                update!(podcast {
                    title: &title,
                    author: author.as_deref(),
                    description: description.as_deref(),
                    description_plain: description_plain.as_deref(),
                    categories: categories.as_deref(),
                    website_url: feed.website_url.as_deref(),
                    image_url: image_url.as_deref(),
                    persons: p2_persons.as_deref(),
                    funding: p2_funding.as_deref(),
                    value: p2_value.as_deref(),
                    live_items: p2_live_items.as_deref(),
                    language: feed.language.as_deref(),
                    moved_to_url: moved_to_url.as_deref(),
                    etag: etag.as_deref(),
                    last_modified: last_modified.as_deref(),
                    last_fetched_at: laravel::now(),
                    consecutive_failures: 0_i64,
                    last_error: None::<String>,
                })
                .await?;

                Ok(added)
            })
            .await?;

            Ok(RefreshResult::Updated { added_episodes: added })
        }
        Err(err) => {
            let message = err.to_string();
            let failures = podcast.consecutive_failures.saturating_add(1);
            let _ = update!(podcast {
                consecutive_failures: failures,
                last_error: Some(message),
                last_fetched_at: laravel::now(),
            })
            .await;

            Ok(RefreshResult::Failed(err))
        }
    }
}

pub async fn refresh(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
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

    match refresh_podcast_record(&mut podcast, mion.allow_private_urls).await? {
        RefreshResult::NotModified => {
            Ok(Json(json!({ "status": "not_modified", "added_episodes": 0 })).into_response())
        }
        RefreshResult::Updated { added_episodes } => {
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

async fn active_subscription(user_id: u64, podcast_id: u64) -> laravel::Result<Option<Subscription>> {
    Subscription::first_where(
        Subscription::user_id.eq(user_id)
            & Subscription::podcast_id.eq(podcast_id)
            & Subscription::deleted_at.is_null(),
    )
    .await
}

pub(crate) async fn ensure_subscription(user_id: u64, podcast_id: u64) -> laravel::Result<Subscription> {
    if let Some(mut sub) =
        Subscription::first_where(Subscription::user_id.eq(user_id) & Subscription::podcast_id.eq(podcast_id)).await?
    {
        if sub.deleted_at.is_some() {
            update!(sub {
                deleted_at: None::<laravel::time::Timestamp>
            })
            .await?;
        }
        return Ok(sub);
    }

    create!(Subscription { user_id, podcast_id }).await
}

pub(crate) async fn ensure_podcast_setting(user_id: u64, podcast_id: u64) -> laravel::Result<PodcastSetting> {
    if let Some(setting) =
        PodcastSetting::first_where(PodcastSetting::user_id.eq(user_id) & PodcastSetting::podcast_id.eq(podcast_id))
            .await?
    {
        return Ok(setting);
    }

    create!(PodcastSetting { user_id, podcast_id }).await
}

async fn upsert_episodes(podcast_id: u64, feed: &ParsedFeed) -> laravel::Result<usize> {
    let mut added = 0;

    for ep in &feed.episodes {
        if insert_episode_if_missing(podcast_id, ep).await? {
            added += 1;
        }
    }

    Ok(added)
}

async fn insert_episode_if_missing(podcast_id: u64, ep: &ParsedEpisode) -> laravel::Result<bool> {
    if let Some(mut existing) =
        Episode::first_where(Episode::podcast_id.eq(podcast_id) & Episode::guid.eq(&ep.guid)).await?
    {
        let transcript_changed = existing.transcript_url.as_deref() != ep.transcript_url.as_deref()
            || existing.transcript_type.as_deref() != ep.transcript_type.as_deref()
            || existing.transcript_language.as_deref() != ep.transcript_language.as_deref();
        let chapters_changed = existing.chapters_url.as_deref() != ep.chapters_url.as_deref()
            || existing.chapters_type.as_deref() != ep.chapters_type.as_deref();
        let soundbites = encode_list(&ep.soundbites);
        let persons = encode_list(&ep.persons);
        let extras_changed = existing.soundbites.as_deref() != soundbites.as_deref()
            || existing.persons.as_deref() != persons.as_deref();
        if transcript_changed || chapters_changed || extras_changed {
            update!(existing {
                transcript_url: ep.transcript_url.as_deref(),
                transcript_type: ep.transcript_type.as_deref(),
                transcript_language: ep.transcript_language.as_deref(),
                chapters_url: ep.chapters_url.as_deref(),
                chapters_type: ep.chapters_type.as_deref(),
                soundbites: soundbites.as_deref(),
                persons: persons.as_deref(),
            })
            .await?;
        }
        return Ok(false);
    }

    create!(Episode {
        podcast_id,
        guid: &ep.guid,
        title: &ep.title,
        description: ep.description.as_deref(),
        description_plain: ep.description_plain.as_deref(),
        audio_url: &ep.audio_url,
        media_type: ep.media_type.as_deref(),
        file_size_bytes: ep.file_size_bytes,
        duration_seconds: ep.duration_seconds,
        image_url: ep.image_url.as_deref(),
        transcript_url: ep.transcript_url.as_deref(),
        transcript_type: ep.transcript_type.as_deref(),
        transcript_language: ep.transcript_language.as_deref(),
        chapters_url: ep.chapters_url.as_deref(),
        chapters_type: ep.chapters_type.as_deref(),
        soundbites: encode_list(&ep.soundbites).as_deref(),
        persons: encode_list(&ep.persons).as_deref(),
        published_at: ep.published_at,
    })
    .await?;

    Ok(true)
}

fn encode_categories(categories: &[String]) -> Option<String> {
    if categories.is_empty() {
        return None;
    }

    serde_json::to_string(categories).ok()
}

pub(crate) fn encode_list<T: serde::Serialize>(items: &[T]) -> Option<String> {
    if items.is_empty() {
        return None;
    }

    serde_json::to_string(items).ok()
}

pub(crate) fn encode_optional<T: serde::Serialize>(item: &Option<T>) -> Option<String> {
    item.as_ref().and_then(|value| serde_json::to_string(value).ok())
}

pub(crate) fn decode_json_list(raw: Option<&str>) -> serde_json::Value {
    raw.and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
        .unwrap_or_else(|| json!([]))
}

fn map_feed_error(err: FeedError) -> ApiError {
    match err {
        FeedError::Ssrf(_) => ApiError::bad_request(err.to_string()),
        FeedError::Parse(_) | FeedError::ResponseTooLarge | FeedError::TooManyRedirects => {
            ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "INVALID_FEED", err.to_string())
        }
        FeedError::HttpStatus(_) | FeedError::Request(_) | FeedError::MissingRedirectLocation => {
            ApiError::new(StatusCode::BAD_GATEWAY, "FEED_FETCH_FAILED", err.to_string())
        }
        FeedError::ClientBuild(_) => {
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR", err.to_string())
        }
    }
}
