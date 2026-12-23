use std::collections::{HashMap, HashSet};

use crate::http::handlers::person_follows::{
    episode_matches_keys, followed_keys as load_followed_keys, podcast_matches_keys,
};
use crate::models::{Episode, FavoriteEpisode, PlaybackPosition, Podcast, PodcastTag, Tag};

use super::filters::{SmartPlaylistFilters, compile_query_regex, date_end_timestamp, date_start_timestamp};

pub(super) async fn evaluate(user_id: u64, filters: &SmartPlaylistFilters) -> laravel::Result<Vec<Episode>> {
    let mut allowed = crate::services::access::accessible_podcast_ids(user_id).await?;
    if allowed.is_empty() {
        return Ok(Vec::new());
    }
    if !filters.podcast_ids.is_empty() {
        allowed.retain(|id| filters.podcast_ids.contains(id));
        if allowed.is_empty() {
            return Ok(Vec::new());
        }
    }
    if !filters.tag_ids.is_empty() {
        let tags = Tag::query()
            .filter(Tag::user_id.eq(user_id) & Tag::id.is_in(filters.tag_ids.clone()))
            .get()
            .await?;
        let tag_ids: Vec<u64> = tags.into_iter().map(|tag| tag.id).collect();
        if tag_ids.is_empty() {
            return Ok(Vec::new());
        }
        let links = PodcastTag::query()
            .filter(PodcastTag::tag_id.is_in(tag_ids))
            .get()
            .await?;
        let tagged: HashSet<u64> = links.into_iter().map(|link| link.podcast_id).collect();
        allowed.retain(|id| tagged.contains(id));
        if allowed.is_empty() {
            return Ok(Vec::new());
        }
    }

    let followed_keys: HashSet<String> = if filters.followed_hosts {
        load_followed_keys(user_id).await?
    } else {
        HashSet::new()
    };
    if filters.followed_hosts && followed_keys.is_empty() {
        return Ok(Vec::new());
    }
    let followed_podcast_ids: HashSet<u64> = if filters.followed_hosts {
        Podcast::query()
            .filter(Podcast::id.is_in(allowed.clone()))
            .get()
            .await?
            .into_iter()
            .filter(|podcast| podcast_matches_keys(podcast, &followed_keys))
            .map(|podcast| podcast.id)
            .collect()
    } else {
        HashSet::new()
    };

    let mut query = Episode::query().filter(Episode::podcast_id.is_in(allowed));
    let query_regex = if filters.query_is_regex {
        filters
            .query
            .as_deref()
            .and_then(|pattern| compile_query_regex(pattern).ok())
    } else {
        None
    };
    if !filters.query_is_regex
        && let Some(term) = filters.query.as_deref()
    {
        query = query.filter(Episode::title.contains(term) | Episode::description_plain.contains(term));
    }
    query = match filters.sort.as_deref().unwrap_or("newest") {
        "oldest" => query.order_by(Episode::published_at.asc()).order_by(Episode::id.asc()),
        "longest" => query
            .order_by(Episode::duration_seconds.desc())
            .order_by(Episode::id.desc()),
        "shortest" => query
            .order_by(Episode::duration_seconds.asc())
            .order_by(Episode::id.asc()),
        "title" => query.order_by(Episode::title.asc()).order_by(Episode::id.asc()),
        _ => query
            .order_by(Episode::published_at.desc())
            .order_by(Episode::id.desc()),
    };
    let episodes = query.get().await?;

    let favorite_ids: HashSet<u64> = if filters.favorite {
        FavoriteEpisode::query()
            .filter(FavoriteEpisode::user_id.eq(user_id))
            .get()
            .await?
            .into_iter()
            .map(|favorite| favorite.episode_id)
            .collect()
    } else {
        HashSet::new()
    };

    let positions: HashMap<u64, PlaybackPosition> = if filters.status.is_some() {
        PlaybackPosition::query()
            .filter(PlaybackPosition::user_id.eq(user_id))
            .get()
            .await?
            .into_iter()
            .map(|position| (position.episode_id, position))
            .collect()
    } else {
        HashMap::new()
    };

    let after = filters.published_after.as_deref().and_then(date_start_timestamp);
    let before = filters.published_before.as_deref().and_then(date_end_timestamp);

    let filtered = episodes
        .into_iter()
        .filter(|episode| {
            if let Some(regex) = query_regex.as_ref() {
                let in_title = regex.is_match(&episode.title);
                let in_description = episode
                    .description_plain
                    .as_deref()
                    .is_some_and(|desc| regex.is_match(desc));
                if !in_title && !in_description {
                    return false;
                }
            }
            if filters.favorite && !favorite_ids.contains(&episode.id) {
                return false;
            }
            if filters.followed_hosts
                && !followed_podcast_ids.contains(&episode.podcast_id)
                && !episode_matches_keys(episode, &followed_keys)
            {
                return false;
            }
            if let Some(status) = filters.status.as_deref() {
                let position = positions.get(&episode.id);
                let completed = position.is_some_and(|item| item.completed);
                let in_progress = position.is_some_and(|item| !item.completed && item.position_seconds > 0);
                let keep = match status {
                    "completed" => completed,
                    "in_progress" => in_progress,
                    "unplayed" => !completed,
                    _ => true,
                };
                if !keep {
                    return false;
                }
            }
            if let Some(min) = filters.min_duration_seconds
                && !episode.duration_seconds.is_some_and(|duration| duration >= min)
            {
                return false;
            }
            if let Some(max) = filters.max_duration_seconds
                && !episode.duration_seconds.is_some_and(|duration| duration <= max)
            {
                return false;
            }
            if after.is_some() || before.is_some() {
                let Some(published) = episode.published_at.map(|value| value.as_second()) else {
                    return false;
                };
                if after.is_some_and(|start| published < start) {
                    return false;
                }
                if before.is_some_and(|end| published > end) {
                    return false;
                }
            }
            true
        })
        .collect();
    Ok(filtered)
}
