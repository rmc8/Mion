use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use laravel::prelude::*;
use serde_json::json;

use crate::models::{Episode, PersonFollow, Podcast, User};
use crate::support::api_error::ApiError;

use super::keys::{
    episode_persons_for_podcasts, follow_json, parse_persons, person_matches, persons_match_keys, podcast_matches_keys,
};

const MAX_EPISODES: u64 = 100;

#[laravel::query]
pub struct PersonFeedQuery {
    pub limit: Option<u64>,
}

/// `GET /api/v1/person-follows/episodes` — recent episodes featuring any followed person.
///
/// # Errors
///
/// Returns a database error when the accessible library or episodes cannot be loaded.
pub async fn feed(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<PersonFeedQuery>,
) -> laravel::Result<Response> {
    let followed = super::followed_keys(user.id).await?;
    if followed.is_empty() {
        return Ok(Json(json!({ "items": [] })).into_response());
    }
    let allowed_podcast_ids = crate::services::access::accessible_podcast_ids(user.id).await?;
    if allowed_podcast_ids.is_empty() {
        return Ok(Json(json!({ "items": [] })).into_response());
    }
    let podcasts = Podcast::query()
        .filter(Podcast::id.is_in(allowed_podcast_ids.clone()))
        .order_by(Podcast::title.asc())
        .get()
        .await?;
    let matched_podcasts: HashSet<u64> = podcasts
        .iter()
        .filter(|podcast| podcast_matches_keys(podcast, &followed))
        .map(|podcast| podcast.id)
        .collect();
    let matched_episode_ids: HashSet<u64> = episode_persons_for_podcasts(&allowed_podcast_ids)
        .await?
        .into_iter()
        .filter(|row| persons_match_keys(Some(&row.persons), &followed))
        .map(|row| row.id)
        .collect();
    let mut matched_episodes = load_matched_episodes(&matched_podcasts, &matched_episode_ids).await?;
    let limit = usize::try_from(query.limit.unwrap_or(MAX_EPISODES).clamp(1, MAX_EPISODES)).unwrap_or(100);
    matched_episodes.truncate(limit);

    let mut podcast_ids: Vec<u64> = matched_episodes.iter().map(|episode| episode.podcast_id).collect();
    podcast_ids.sort_unstable();
    podcast_ids.dedup();
    let podcast_speeds = crate::http::handlers::podcasts::podcast_speeds_for_user(user.id, &podcast_ids).await?;
    let podcasts_by_id: HashMap<u64, &Podcast> = podcasts.iter().map(|podcast| (podcast.id, podcast)).collect();
    let items: Vec<serde_json::Value> = matched_episodes
        .iter()
        .map(|episode| {
            crate::support::artwork::episode_value(
                episode,
                podcasts_by_id.get(&episode.podcast_id).copied(),
                podcast_speeds.get(&episode.podcast_id).copied().unwrap_or(1.0),
            )
        })
        .collect();
    Ok(Json(json!({ "items": items })).into_response())
}

/// Lists podcasts and episodes featuring a followed person across the accessible library.
///
/// # Errors
///
/// Returns a database error when the podcasts or episodes cannot be loaded.
pub async fn episodes(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(follow) = PersonFollow::first_where(PersonFollow::id.eq(id) & PersonFollow::user_id.eq(user.id)).await?
    else {
        return Ok(ApiError::not_found("Followed person not found.").into_response());
    };

    let allowed_podcast_ids = crate::services::access::accessible_podcast_ids(user.id).await?;
    if allowed_podcast_ids.is_empty() {
        return Ok(Json(json!({
            "follow": follow_json(&follow),
            "podcasts": [],
            "episodes": [],
        }))
        .into_response());
    }

    let podcasts = Podcast::query()
        .filter(Podcast::id.is_in(allowed_podcast_ids.clone()))
        .order_by(Podcast::title.asc())
        .get()
        .await?;
    let matched_podcasts = matched_podcast_ids(&podcasts, &follow.person_key);
    let matched_episode_ids = matched_episode_ids(&allowed_podcast_ids, &follow.person_key).await?;
    let matched_episodes = load_matched_episodes(&matched_podcasts, &matched_episode_ids).await?;

    Ok(Json(build_follow_response(
        &follow,
        &podcasts,
        &matched_podcasts,
        matched_episodes,
    ))
    .into_response())
}

fn matched_podcast_ids(podcasts: &[Podcast], key: &str) -> HashSet<u64> {
    podcasts
        .iter()
        .filter(|podcast| person_matches(&parse_persons(podcast.persons.as_deref()), key))
        .map(|podcast| podcast.id)
        .collect()
}

async fn matched_episode_ids(allowed_podcast_ids: &[u64], key: &str) -> laravel::Result<HashSet<u64>> {
    let rows = episode_persons_for_podcasts(allowed_podcast_ids).await?;
    Ok(rows
        .into_iter()
        .filter(|row| person_matches(&parse_persons(Some(&row.persons)), key))
        .map(|row| row.id)
        .collect())
}

async fn load_matched_episodes(
    matched_podcast_ids: &HashSet<u64>,
    matched_episode_ids: &HashSet<u64>,
) -> laravel::Result<Vec<Episode>> {
    let mut matched_episodes: Vec<Episode> = Vec::new();
    if !matched_podcast_ids.is_empty() {
        let ids: Vec<u64> = matched_podcast_ids.iter().copied().collect();
        matched_episodes.extend(
            Episode::query()
                .filter(Episode::podcast_id.is_in(ids))
                .order_by(Episode::published_at.desc())
                .order_by(Episode::id.desc())
                .limit(MAX_EPISODES)
                .get()
                .await?,
        );
    }
    if !matched_episode_ids.is_empty() {
        let seen: HashSet<u64> = matched_episodes.iter().map(|episode| episode.id).collect();
        let episode_ids: Vec<u64> = matched_episode_ids
            .iter()
            .copied()
            .filter(|episode_id| !seen.contains(episode_id))
            .collect();
        if !episode_ids.is_empty() {
            matched_episodes.extend(
                Episode::query()
                    .filter(Episode::id.is_in(episode_ids))
                    .order_by(Episode::published_at.desc())
                    .order_by(Episode::id.desc())
                    .limit(MAX_EPISODES)
                    .get()
                    .await?,
            );
        }
    }
    matched_episodes.sort_by_key(|episode| (Reverse(episode.published_at), Reverse(episode.id)));
    matched_episodes.truncate(usize::try_from(MAX_EPISODES).unwrap_or(usize::MAX));
    Ok(matched_episodes)
}

fn build_follow_response(
    follow: &PersonFollow,
    podcasts: &[Podcast],
    matched_podcast_ids: &HashSet<u64>,
    matched_episodes: Vec<Episode>,
) -> serde_json::Value {
    let podcasts_by_id: HashMap<u64, &Podcast> = podcasts.iter().map(|podcast| (podcast.id, podcast)).collect();
    let mut podcast_ids: HashSet<u64> = matched_podcast_ids.clone();
    for episode in &matched_episodes {
        podcast_ids.insert(episode.podcast_id);
    }

    let mut podcasts_json: Vec<serde_json::Value> = podcast_ids
        .into_iter()
        .filter_map(|podcast_id| podcasts_by_id.get(&podcast_id))
        .map(|podcast| {
            json!({
                "id": podcast.id,
                "title": podcast.title,
                "image_url": podcast.image_url,
            })
        })
        .collect();
    podcasts_json.sort_by(|left, right| left["title"].as_str().cmp(&right["title"].as_str()));

    let episodes_json: Vec<serde_json::Value> = matched_episodes
        .into_iter()
        .map(|episode| {
            let podcast = podcasts_by_id.get(&episode.podcast_id);
            json!({
                "id": episode.id,
                "title": episode.title,
                "podcast_id": episode.podcast_id,
                "podcast_title": podcast.map(|value| value.title.as_str()),
                "image_url": episode
                    .image_url
                    .as_deref()
                    .or_else(|| podcast.and_then(|value| value.image_url.as_deref())),
                "duration_seconds": episode.duration_seconds,
                "published_at": episode.published_at,
            })
        })
        .collect();

    json!({
        "follow": follow_json(follow),
        "podcasts": podcasts_json,
        "episodes": episodes_json,
    })
}
