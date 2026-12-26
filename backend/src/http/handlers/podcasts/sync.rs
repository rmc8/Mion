use std::collections::HashMap;
use std::time::Duration;

use laravel::db;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use serde_json::json;

use crate::config::mion::Mion;
use crate::models::{AUTO_QUEUE_NONE, AUTO_QUEUE_PLAY_NEXT, Episode, Podcast, PodcastSetting, Subscription};
use crate::services::rss::{self, FeedError, FetchOutcome, ParsedEpisode, ParsedFeed};

const FETCH_INTERVAL_MIN_SECONDS: i64 = 3600;
const FETCH_INTERVAL_MAX_SECONDS: i64 = 86400;
const FETCH_INTERVAL_DEFAULT_SECONDS: i64 = 21600;
const RECENT_EPISODE_SAMPLE: u64 = 10;
const STALE_FETCH_THRESHOLD_SECONDS: i64 = 3600;
const STALE_REFRESH_TIMEOUT: Duration = Duration::from_secs(2);
const REFRESH_LOCK_TTL: Duration = Duration::from_secs(120);

/// Derives the next fetch interval from recent publish dates: one quarter of the median
/// interval between episodes, clamped to 1..=24 hours.
#[must_use]
pub(crate) fn derive_fetch_interval_seconds(published_at_desc: &[i64]) -> i64 {
    let mut intervals: Vec<i64> = published_at_desc
        .windows(2)
        .filter_map(|pair| {
            let delta = pair[0].saturating_sub(pair[1]);
            (delta > 0).then_some(delta)
        })
        .collect();
    if intervals.is_empty() {
        return FETCH_INTERVAL_DEFAULT_SECONDS;
    }
    intervals.sort_unstable();
    let median = intervals[intervals.len() / 2];
    (median / 4).clamp(FETCH_INTERVAL_MIN_SECONDS, FETCH_INTERVAL_MAX_SECONDS)
}

/// Returns true when the podcast has not been fetched for more than one hour.
#[must_use]
pub(crate) fn fetch_is_stale(last_fetched_at: Option<Timestamp>, now_seconds: i64) -> bool {
    last_fetched_at.is_none_or(|last| now_seconds.saturating_sub(last.as_second()) > STALE_FETCH_THRESHOLD_SECONDS)
}

/// Current wall clock in Unix seconds.
#[must_use]
pub(crate) fn current_timestamp_seconds() -> i64 {
    laravel::now().timestamp().as_second()
}

/// Result of checking a podcast for a stale on-demand refresh.
pub(crate) enum StaleRefreshOutcome {
    Skipped,
    Refreshed { added_episode_ids: Vec<u64> },
    InProgress,
}

pub(crate) async fn refresh_stale_podcast(mion: &Mion, podcast: &mut Podcast) -> laravel::Result<StaleRefreshOutcome> {
    if podcast.is_local || !fetch_is_stale(podcast.last_fetched_at, current_timestamp_seconds()) {
        return Ok(StaleRefreshOutcome::Skipped);
    }

    let lock_key = format!("podcast_refresh:{}", podcast.id);
    if !laravel::cache::add(&lock_key, true, REFRESH_LOCK_TTL).await? {
        return Ok(StaleRefreshOutcome::InProgress);
    }

    let outcome = tokio::time::timeout(STALE_REFRESH_TIMEOUT, refresh_podcast_record(podcast, mion, false)).await;
    match outcome {
        Ok(Ok(RefreshResult::Updated { added_episode_ids, .. })) => {
            release_refresh_lock(&lock_key).await;
            Ok(StaleRefreshOutcome::Refreshed { added_episode_ids })
        }
        Ok(Ok(RefreshResult::NotModified | RefreshResult::Failed(_))) => {
            release_refresh_lock(&lock_key).await;
            Ok(StaleRefreshOutcome::Refreshed {
                added_episode_ids: Vec::new(),
            })
        }
        Ok(Err(err)) => {
            release_refresh_lock(&lock_key).await;
            Err(err)
        }
        Err(_) => {
            let mion = mion.clone();
            let podcast_id = podcast.id;
            tokio::spawn(async move {
                if let Ok(Some(mut podcast)) = Podcast::find(podcast_id).await {
                    let _ = refresh_podcast_record(&mut podcast, &mion, false).await;
                }
                release_refresh_lock(&lock_key).await;
            });
            Ok(StaleRefreshOutcome::InProgress)
        }
    }
}

async fn release_refresh_lock(lock_key: &str) {
    if let Err(err) = laravel::cache::forget(lock_key).await {
        tracing::warn!(error = %err, key = lock_key, "failed to release podcast refresh lock");
    }
}

pub(crate) async fn update_fetch_schedule(podcast: &mut Podcast) -> laravel::Result<()> {
    let episodes = Episode::query()
        .filter(Episode::podcast_id.eq(podcast.id) & Episode::published_at.is_not_null())
        .order_by(Episode::published_at.desc())
        .order_by(Episode::id.desc())
        .limit(RECENT_EPISODE_SAMPLE)
        .get()
        .await?;
    let published_at: Vec<i64> = episodes
        .into_iter()
        .filter_map(|episode| episode.published_at.map(|value| value.as_second()))
        .collect();
    let interval = derive_fetch_interval_seconds(&published_at);
    let next_fetch_at = Timestamp::from_second(current_timestamp_seconds().saturating_add(interval)).ok();
    update!(podcast {
        fetch_interval_seconds: Some(interval),
        next_fetch_at,
    })
    .await?;
    Ok(())
}

/// Creates a podcast from a freshly fetched feed, stores its episodes, and schedules its
/// next adaptive fetch.
pub(crate) async fn create_podcast_from_feed(
    feed: &ParsedFeed,
    final_url: &str,
    moved_to_url: Option<&str>,
    etag: Option<&str>,
    last_modified: Option<&str>,
    allow_private: bool,
) -> laravel::Result<Podcast> {
    let stored_url = moved_to_url.unwrap_or(final_url);
    let image_url = match feed.image_url.as_deref().map(str::trim).filter(|url| !url.is_empty()) {
        Some(url) => Some(url.to_string()),
        None => match feed.website_url.as_deref() {
            Some(site) => crate::services::site_icon::discover(site, stored_url, allow_private).await,
            None => None,
        },
    };
    let categories = encode_categories(&feed.categories);
    let persons = encode_list(&feed.persons);
    let funding = encode_list(&feed.funding);
    let value = encode_optional(&feed.value);
    let live_items = encode_list(&feed.live_items);

    let mut podcast = db::transaction(async |_| {
        let podcast = create!(Podcast {
            rss_url: stored_url,
            title: &feed.title,
            author: feed.author.as_deref(),
            description: feed.description.as_deref(),
            description_plain: feed.description_plain.as_deref(),
            categories: categories.as_deref(),
            website_url: feed.website_url.as_deref(),
            image_url: image_url.as_deref(),
            persons: persons.as_deref(),
            funding: funding.as_deref(),
            value: value.as_deref(),
            live_items: live_items.as_deref(),
            language: feed.language.as_deref(),
            explicit: feed.explicit,
            is_shared: false,
            moved_to_url,
            etag,
            last_modified,
            last_fetched_at: laravel::now(),
        })
        .await?;
        let _ = upsert_episodes(podcast.id, feed).await?;
        Ok(podcast)
    })
    .await?;

    update_fetch_schedule(&mut podcast).await?;
    Ok(podcast)
}

pub(crate) enum RefreshResult {
    NotModified,
    Updated {
        added_episodes: usize,
        added_episode_ids: Vec<u64>,
    },
    Failed(FeedError),
}

pub(crate) async fn subscribe_url_for_user(
    user_id: u64,
    rss_url: &str,
    mion: &Mion,
) -> laravel::Result<Result<(Podcast, bool), FeedError>> {
    let allow_private_urls = mion.allow_private_urls;
    let resolved = match crate::services::apple_podcasts::resolve_url(rss_url, allow_private_urls).await {
        Ok(url) => url,
        Err(message) => return Ok(Err(FeedError::Source(message))),
    };
    if let Some(source_url) = crate::services::ytdlp_sources::normalize_source_url(&resolved) {
        return Ok(subscribe_source_for_user(user_id, &source_url, mion)
            .await?
            .map_err(FeedError::Source));
    }
    let rss_url = resolved.as_str();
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
        let podcast = create_podcast_from_feed(
            &feed,
            &final_url,
            moved_to_url.as_deref(),
            etag.as_deref(),
            last_modified.as_deref(),
            allow_private_urls,
        )
        .await?;
        (podcast, true)
    };

    ensure_subscription(user_id, podcast.id).await?;
    ensure_podcast_setting(user_id, podcast.id).await?;

    Ok(Ok((podcast, created)))
}

async fn sync_source_episodes(
    podcast_id: u64,
    episodes: &[crate::services::ytdlp_sources::SourceEpisode],
) -> laravel::Result<Vec<u64>> {
    let mut added = Vec::new();
    for episode in episodes {
        let guid = format!("ytdlp:{}", episode.id);
        if Episode::first_where(Episode::podcast_id.eq(podcast_id) & Episode::guid.eq(&guid))
            .await?
            .is_some()
        {
            continue;
        }
        let saved = create!(Episode {
            podcast_id,
            guid: &guid,
            title: &episode.title,
            audio_url: &episode.url,
            media_type: Some(crate::services::ytdlp_sources::MEDIA_TYPE),
            duration_seconds: episode.duration_seconds,
            published_at: episode.published_at,
        })
        .await?;
        added.push(saved.id);
    }
    Ok(added)
}

pub(crate) async fn subscribe_source_for_user(
    user_id: u64,
    source_url: &str,
    mion: &Mion,
) -> laravel::Result<Result<(Podcast, bool), String>> {
    if !mion.ytdlp_enabled {
        return Ok(Err(
            "Twitch/Dailymotion subscriptions require YTDLP_ENABLED=true and yt-dlp on the host.".to_string(),
        ));
    }
    let existing = Podcast::first_where(Podcast::rss_url.eq(source_url)).await?;
    let (podcast, created) = if let Some(podcast) = existing {
        (podcast, false)
    } else {
        let episodes = match crate::services::ytdlp_sources::fetch_source_episodes(
            source_url,
            &mion.ytdlp_binary,
            &mion.ytdlp_cookies_file,
            &mion.ytdlp_extra_args,
            50,
            Duration::from_secs(120),
        )
        .await
        {
            Ok(episodes) => episodes,
            Err(message) => return Ok(Err(message)),
        };
        let (provider, channel) = crate::services::ytdlp_sources::describe_source(source_url);
        let title = format!("{provider} · {channel}");
        let mut podcast = create!(Podcast {
            rss_url: source_url,
            title: &title,
            website_url: Some(source_url),
            last_fetched_at: Some(laravel::now()),
        })
        .await?;
        sync_source_episodes(podcast.id, &episodes).await?;
        update_fetch_schedule(&mut podcast).await?;
        (podcast, true)
    };
    ensure_subscription(user_id, podcast.id).await?;
    ensure_podcast_setting(user_id, podcast.id).await?;
    Ok(Ok((podcast, created)))
}

async fn refresh_source_podcast(
    podcast: &mut Podcast,
    mion: &Mion,
    source_url: &str,
) -> laravel::Result<RefreshResult> {
    if !mion.ytdlp_enabled {
        return Ok(RefreshResult::Failed(FeedError::Source(
            "Twitch/Dailymotion subscriptions require YTDLP_ENABLED=true and yt-dlp on the host.".to_string(),
        )));
    }
    let episodes = match crate::services::ytdlp_sources::fetch_source_episodes(
        source_url,
        &mion.ytdlp_binary,
        &mion.ytdlp_cookies_file,
        &mion.ytdlp_extra_args,
        50,
        Duration::from_secs(120),
    )
    .await
    {
        Ok(episodes) => episodes,
        Err(message) => {
            let error = FeedError::Source(message);
            update!(podcast {
                consecutive_failures: podcast.consecutive_failures.saturating_add(1),
                last_error: Some(error.to_string()),
            })
            .await?;
            return Ok(RefreshResult::Failed(error));
        }
    };
    let added_episode_ids = sync_source_episodes(podcast.id, &episodes).await?;
    update!(podcast {
        last_fetched_at: laravel::now(),
        consecutive_failures: 0_i64,
        last_error: None::<String>,
    })
    .await?;
    update_fetch_schedule(podcast).await?;
    Ok(RefreshResult::Updated {
        added_episodes: added_episode_ids.len(),
        added_episode_ids,
    })
}

pub(crate) async fn refresh_podcast_record(
    podcast: &mut Podcast,
    mion: &Mion,
    force: bool,
) -> laravel::Result<RefreshResult> {
    if podcast.youtube_single_video_id.is_some() {
        return Ok(RefreshResult::NotModified);
    }
    if let Some(source_url) = crate::services::ytdlp_sources::normalize_source_url(&podcast.rss_url) {
        return refresh_source_podcast(podcast, mion, &source_url).await;
    }
    let allow_private_urls = mion.allow_private_urls;
    let outcome = rss::fetch_feed(
        &podcast.rss_url,
        if force { None } else { podcast.etag.as_deref() },
        if force { None } else { podcast.last_modified.as_deref() },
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
            update_fetch_schedule(podcast).await?;

            Ok(RefreshResult::NotModified)
        }
        Ok(FetchOutcome::Fetched {
            feed,
            moved_to_url,
            etag,
            last_modified,
            ..
        }) => {
            let discovered_image = if podcast.image_url_overridden
                || feed.image_url.as_deref().is_some_and(|url| !url.trim().is_empty())
            {
                None
            } else {
                crate::services::site_icon::cached_for_podcast(
                    podcast.id,
                    feed.website_url.as_deref().or(podcast.website_url.as_deref()),
                    &podcast.rss_url,
                    allow_private_urls,
                    force,
                )
                .await
            };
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
                } else if let Some(feed_image) = feed.image_url.as_deref().map(str::trim).filter(|url| !url.is_empty())
                {
                    Some(feed_image.to_string())
                } else {
                    discovered_image.clone().or_else(|| podcast.image_url.clone())
                };
                let website_url = feed.website_url.clone().or_else(|| podcast.website_url.clone());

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
                    website_url: website_url.as_deref(),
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
            update_fetch_schedule(podcast).await?;

            Ok(RefreshResult::Updated {
                added_episodes: added.len(),
                added_episode_ids: added,
            })
        }
        Err(err) => {
            let message = err.to_string();
            let failures = podcast.consecutive_failures.saturating_add(1);
            let retry_interval = podcast
                .fetch_interval_seconds
                .unwrap_or(FETCH_INTERVAL_MIN_SECONDS)
                .max(FETCH_INTERVAL_MIN_SECONDS);
            let next_fetch_at = Timestamp::from_second(current_timestamp_seconds().saturating_add(retry_interval)).ok();
            let _ = update!(podcast {
                consecutive_failures: failures,
                last_error: Some(message),
                last_fetched_at: laravel::now(),
                next_fetch_at,
            })
            .await;

            Ok(RefreshResult::Failed(err))
        }
    }
}

pub(super) async fn active_subscription(user_id: u64, podcast_id: u64) -> laravel::Result<Option<Subscription>> {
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

pub(crate) async fn podcast_speeds_for_user(user_id: u64, podcast_ids: &[u64]) -> laravel::Result<HashMap<u64, f64>> {
    if podcast_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut ids = podcast_ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    Ok(PodcastSetting::query()
        .filter(PodcastSetting::user_id.eq(user_id) & PodcastSetting::podcast_id.is_in(ids))
        .get()
        .await?
        .into_iter()
        .map(|setting| (setting.podcast_id, setting.playback_speed))
        .collect())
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

pub(super) async fn upsert_episodes(podcast_id: u64, feed: &ParsedFeed) -> laravel::Result<Vec<u64>> {
    let mut added = Vec::new();
    let podcast = Podcast::find(podcast_id).await?;
    let title_regex = podcast
        .as_ref()
        .and_then(|podcast| podcast.include_title_regex.as_deref())
        .and_then(|pattern| regex::Regex::new(pattern).ok());
    let description_regex = podcast
        .as_ref()
        .and_then(|podcast| podcast.include_description_regex.as_deref())
        .and_then(|pattern| regex::Regex::new(pattern).ok());
    let min_age_days = podcast.as_ref().and_then(|podcast| podcast.min_age_days);
    let max_age_days = podcast.as_ref().and_then(|podcast| podcast.max_age_days);
    let now_seconds = laravel::now().timestamp().as_second();

    for ep in &feed.episodes {
        if let Some(regex) = &title_regex
            && !regex.is_match(&ep.title)
        {
            continue;
        }
        if let Some(regex) = &description_regex {
            let description = ep
                .description_plain
                .as_deref()
                .or(ep.description.as_deref())
                .unwrap_or_default();
            if !regex.is_match(description) {
                continue;
            }
        }
        if (min_age_days.is_some() || max_age_days.is_some())
            && let Some(published_at) = ep.published_at
        {
            let age_days = (now_seconds - published_at.as_second()).max(0) / 86_400;
            if min_age_days.is_some_and(|min| min > 0 && age_days < min)
                || max_age_days.is_some_and(|max| max > 0 && age_days > max)
            {
                continue;
            }
        }
        if let Some(episode_id) = insert_episode_if_missing(podcast_id, ep).await? {
            added.push(episode_id);
        }
    }

    Ok(added)
}

pub(crate) async fn auto_queue_new_episodes(podcast_id: u64, episode_ids: &[u64]) -> laravel::Result<usize> {
    if episode_ids.is_empty() {
        return Ok(0);
    }
    let subscriber_ids: Vec<u64> = Subscription::query()
        .filter(Subscription::podcast_id.eq(podcast_id) & Subscription::deleted_at.is_null())
        .get()
        .await?
        .into_iter()
        .map(|subscription| subscription.user_id)
        .collect();
    if subscriber_ids.is_empty() {
        return Ok(0);
    }
    let settings = PodcastSetting::query()
        .filter(PodcastSetting::podcast_id.eq(podcast_id) & PodcastSetting::user_id.is_in(subscriber_ids))
        .get()
        .await?;
    let mut queued = 0;
    for setting in settings {
        if setting.auto_queue_mode.is_empty() || setting.auto_queue_mode == AUTO_QUEUE_NONE {
            continue;
        }
        let mode = if setting.auto_queue_mode == AUTO_QUEUE_PLAY_NEXT {
            "play_next"
        } else {
            "append"
        };
        // Push oldest first so `play_next` leaves the newest on top and `append` keeps chronological order.
        for episode_id in episode_ids.iter().rev() {
            crate::http::handlers::queue::add_episode_to_queue(setting.user_id, *episode_id, mode).await?;
            queued += 1;
        }
    }
    Ok(queued)
}

/// Auto-queues new episodes according to subscriber settings and sends push notifications.
pub(crate) async fn notify_and_auto_queue(
    mion: &Mion,
    podcast: &Podcast,
    added_episode_ids: &[u64],
) -> laravel::Result<()> {
    if added_episode_ids.is_empty() {
        return Ok(());
    }
    auto_queue_new_episodes(podcast.id, added_episode_ids).await?;
    crate::services::push::notify_new_episodes(mion, podcast, added_episode_ids).await;
    Ok(())
}

async fn insert_episode_if_missing(podcast_id: u64, ep: &ParsedEpisode) -> laravel::Result<Option<u64>> {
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
        return Ok(None);
    }

    let created = create!(Episode {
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

    Ok(Some(created.id))
}

pub(super) fn encode_categories(categories: &[String]) -> Option<String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derive_fetch_interval_uses_quarter_of_median_with_clamps() {
        assert_eq!(derive_fetch_interval_seconds(&[]), FETCH_INTERVAL_DEFAULT_SECONDS);
        assert_eq!(derive_fetch_interval_seconds(&[1_000]), FETCH_INTERVAL_DEFAULT_SECONDS);
        assert_eq!(derive_fetch_interval_seconds(&[10_000, 6_400]), 3_600);
        assert_eq!(derive_fetch_interval_seconds(&[1_000_000, 1_000_000 - 86_400]), 21_600);
        assert_eq!(
            derive_fetch_interval_seconds(&[1_000_000, 1_000_000 - 7 * 86_400]),
            FETCH_INTERVAL_MAX_SECONDS
        );
    }

    #[test]
    fn fetch_is_stale_requires_more_than_one_hour_since_last_fetch() {
        let now = 10_000_000;
        assert!(fetch_is_stale(None, now));
        assert!(!fetch_is_stale(Timestamp::from_second(now).ok(), now));
        assert!(!fetch_is_stale(Timestamp::from_second(now - 3_600).ok(), now));
        assert!(fetch_is_stale(Timestamp::from_second(now - 3_601).ok(), now));
    }
}
