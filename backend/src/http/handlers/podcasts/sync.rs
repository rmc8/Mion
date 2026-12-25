use std::collections::HashMap;

use laravel::db;
use laravel::model::{create, update};
use serde_json::json;

use crate::models::{AUTO_QUEUE_NONE, AUTO_QUEUE_PLAY_NEXT, Episode, Podcast, PodcastSetting, Subscription};
use crate::services::rss::{self, FeedError, FetchOutcome, ParsedEpisode, ParsedFeed};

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

            let _ = upsert_episodes(podcast.id, &feed).await?;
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
    force: bool,
) -> laravel::Result<RefreshResult> {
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

            Ok(RefreshResult::Updated {
                added_episodes: added.len(),
                added_episode_ids: added,
            })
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

    for ep in &feed.episodes {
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
