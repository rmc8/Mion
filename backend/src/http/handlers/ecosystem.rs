use std::collections::HashMap;

use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;

use crate::config::mion::Mion;
use crate::http::handlers::{feeds, media};
use crate::models::{Episode, Playlist, PlaylistItem, Podcast, QueueItem, User};
use crate::support::api_error::ApiError;

const PLAYER_KEY_NAME: &str = "Media player playlist";
const LIBRARY_LIMIT: u64 = 200;
const PODCAST_LIMIT: u64 = 100;

fn sanitize_m3u_text(value: &str) -> String {
    value
        .chars()
        .map(|ch| if matches!(ch, '\n' | '\r') { ' ' } else { ch })
        .collect::<String>()
        .trim()
        .to_string()
}

/// Renders one M3U8 `#EXTINF` entry and stream URL.
#[must_use]
pub fn format_m3u_entry(
    episode_id: u64,
    title: &str,
    podcast_title: Option<&str>,
    duration_seconds: Option<i64>,
    origin: &str,
    token: &str,
) -> String {
    let mut title = sanitize_m3u_text(title);
    if let Some(show) = podcast_title.map(sanitize_m3u_text).filter(|show| !show.is_empty()) {
        title = format!("{title} ({show})");
    }
    let duration = duration_seconds.filter(|seconds| *seconds >= 0).unwrap_or(-1);
    format!("#EXTINF:{duration},{title}\n{origin}/api/v1/players/{token}/media/{episode_id}\n")
}

/// Renders an M3U8 playlist for external players such as Mopidy and Kodi.
#[must_use]
pub fn render_m3u(origin: &str, token: &str, entries: &[(&Episode, Option<&Podcast>)]) -> String {
    let mut out = String::from("#EXTM3U\n");
    for (episode, podcast) in entries {
        out.push_str(&format_m3u_entry(
            episode.id,
            &episode.title,
            podcast.map(|show| show.title.as_str()),
            episode.duration_seconds,
            origin,
            token,
        ));
    }
    out
}

fn m3u_response(body: String, filename: &str) -> Response {
    let mut response = (StatusCode::OK, body).into_response();
    response.headers_mut().insert(
        http::header::CONTENT_TYPE,
        http::HeaderValue::from_static("audio/x-mpegurl; charset=utf-8"),
    );
    if let Ok(value) = format!("inline; filename=\"{filename}\"").parse() {
        response.headers_mut().insert(http::header::CONTENT_DISPOSITION, value);
    }
    response
}

async fn issue_token(user_id: u64) -> laravel::Result<String> {
    let token = feeds::rotate_named_key(user_id, PLAYER_KEY_NAME).await?;
    Ok(token.plaintext)
}

fn to_entries(episodes: Vec<Episode>, podcasts: HashMap<u64, Podcast>) -> Vec<(Episode, Option<Podcast>)> {
    episodes
        .into_iter()
        .map(|episode| {
            let podcast = podcasts.get(&episode.podcast_id).cloned();
            (episode, podcast)
        })
        .collect()
}

/// `GET /api/v1/library/m3u` — latest accessible episodes for Mopidy / Kodi.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn library_m3u(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let podcast_ids = crate::services::access::accessible_podcast_ids(user.id).await?;
    if podcast_ids.is_empty() {
        let token = issue_token(user.id).await?;
        return Ok(m3u_response(
            render_m3u(&feeds::request_origin(&request), &token, &[]),
            "mion-library.m3u",
        ));
    }
    let podcasts: HashMap<u64, Podcast> = Podcast::query()
        .filter(Podcast::id.is_in(podcast_ids.clone()))
        .get()
        .await?
        .into_iter()
        .map(|podcast| (podcast.id, podcast))
        .collect();
    let episodes = Episode::query()
        .filter(Episode::podcast_id.is_in(podcast_ids))
        .order_by(Episode::published_at.desc())
        .order_by(Episode::id.desc())
        .limit(LIBRARY_LIMIT)
        .get()
        .await?;
    let token = issue_token(user.id).await?;
    let entries = to_entries(episodes, podcasts);
    let refs: Vec<(&Episode, Option<&Podcast>)> = entries
        .iter()
        .map(|(episode, podcast)| (episode, podcast.as_ref()))
        .collect();
    Ok(m3u_response(
        render_m3u(&feeds::request_origin(&request), &token, &refs),
        "mion-library.m3u",
    ))
}

/// `GET /api/v1/podcasts/{id}/m3u` — latest episodes of one accessible podcast.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn podcast_m3u(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    request: Request,
) -> laravel::Result<Response> {
    if !crate::services::access::can_access_podcast(user.id, id).await? {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    }
    let Some(podcast) = Podcast::find(id).await? else {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    };
    let episodes = Episode::query()
        .filter(Episode::podcast_id.eq(id))
        .order_by(Episode::published_at.desc())
        .order_by(Episode::id.desc())
        .limit(PODCAST_LIMIT)
        .get()
        .await?;
    let token = issue_token(user.id).await?;
    let refs: Vec<(&Episode, Option<&Podcast>)> = episodes.iter().map(|episode| (episode, Some(&podcast))).collect();
    Ok(m3u_response(
        render_m3u(&feeds::request_origin(&request), &token, &refs),
        &format!("mion-podcast-{id}.m3u"),
    ))
}

/// `GET /api/v1/playlists/{id}/m3u` — a user's playlist in queue order.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn playlist_m3u(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(playlist) = Playlist::first_where(Playlist::id.eq(id) & Playlist::user_id.eq(user.id)).await? else {
        return Ok(ApiError::not_found("Playlist not found.").into_response());
    };
    let items = PlaylistItem::query()
        .filter(PlaylistItem::playlist_id.eq(playlist.id))
        .order_by(PlaylistItem::position.asc())
        .get()
        .await?;
    let episode_ids: Vec<u64> = items.iter().map(|item| item.episode_id).collect();
    let token = issue_token(user.id).await?;
    let origin = feeds::request_origin(&request);
    let (episodes, podcasts) = load_accessible_episodes(user.id, episode_ids).await?;
    let entries = ordered_entries(
        &items.iter().map(|item| item.episode_id).collect::<Vec<_>>(),
        episodes,
        podcasts,
    );
    let refs: Vec<(&Episode, Option<&Podcast>)> = entries
        .iter()
        .map(|(episode, podcast)| (episode, podcast.as_ref()))
        .collect();
    Ok(m3u_response(
        render_m3u(&origin, &token, &refs),
        &format!("mion-playlist-{}.m3u", playlist.id),
    ))
}

/// `GET /api/v1/queue/m3u` — the user's playback queue.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn queue_m3u(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let items = QueueItem::query()
        .filter(QueueItem::user_id.eq(user.id))
        .order_by(QueueItem::position.asc())
        .get()
        .await?;
    let order: Vec<u64> = items.iter().map(|item| item.episode_id).collect();
    let token = issue_token(user.id).await?;
    let (episodes, podcasts) = load_accessible_episodes(user.id, order.clone()).await?;
    let entries = ordered_entries(&order, episodes, podcasts);
    let refs: Vec<(&Episode, Option<&Podcast>)> = entries
        .iter()
        .map(|(episode, podcast)| (episode, podcast.as_ref()))
        .collect();
    Ok(m3u_response(
        render_m3u(&feeds::request_origin(&request), &token, &refs),
        "mion-queue.m3u",
    ))
}

async fn load_accessible_episodes(
    user_id: u64,
    episode_ids: Vec<u64>,
) -> laravel::Result<(HashMap<u64, Episode>, HashMap<u64, Podcast>)> {
    if episode_ids.is_empty() {
        return Ok((HashMap::new(), HashMap::new()));
    }
    let accessible_ids = crate::services::access::accessible_podcast_ids(user_id).await?;
    let episodes: HashMap<u64, Episode> = Episode::query()
        .filter(Episode::id.is_in(episode_ids) & Episode::podcast_id.is_in(accessible_ids.clone()))
        .get()
        .await?
        .into_iter()
        .map(|episode| (episode.id, episode))
        .collect();
    let podcast_ids: Vec<u64> = episodes.values().map(|episode| episode.podcast_id).collect();
    let podcasts: HashMap<u64, Podcast> = if podcast_ids.is_empty() {
        HashMap::new()
    } else {
        Podcast::query()
            .filter(Podcast::id.is_in(podcast_ids))
            .get()
            .await?
            .into_iter()
            .map(|podcast| (podcast.id, podcast))
            .collect()
    };
    Ok((episodes, podcasts))
}

fn ordered_entries(
    order: &[u64],
    mut episodes: HashMap<u64, Episode>,
    podcasts: HashMap<u64, Podcast>,
) -> Vec<(Episode, Option<Podcast>)> {
    order
        .iter()
        .filter_map(|id| episodes.remove(id))
        .map(|episode| {
            let podcast = podcasts.get(&episode.podcast_id).cloned();
            (episode, podcast)
        })
        .collect()
}

/// `GET /api/v1/episodes/{id}/stream-url` — fresh player URL for one accessible episode.
///
/// Used by external clients such as the Mopidy plugin that need a playable URL
/// without exporting a whole M3U playlist.
///
/// # Errors
///
/// Returns a database error if the access check or token rotation fails.
pub async fn episode_stream_url(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    request: Request,
) -> laravel::Result<Response> {
    if crate::services::access::accessible_episode(user.id, id)
        .await?
        .is_none()
    {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    }
    let token = issue_token(user.id).await?;
    let origin = feeds::request_origin(&request);
    Ok(Json(serde_json::json!({
        "episode_id": id,
        "url": format!("{origin}/api/v1/players/{token}/media/{id}"),
    }))
    .into_response())
}

/// Public media endpoint authenticated by a rotating player token (no headers/cookies needed).
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn media(
    Params((token, episode_id)): Params<(String, u64)>,
    mion: Section<Mion>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = feeds::user_for_feed_token(&token).await? else {
        return Ok(ApiError::not_found("Media not found.").into_response());
    };
    media::stream_episode_for_user(user.id, episode_id, &mion, request).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_m3u_entry_escapes_newlines_and_uses_duration() {
        let out = format_m3u_entry(
            5,
            "Line one\nLine two",
            None,
            Some(125),
            "https://example.com",
            "mion_token",
        );
        assert_eq!(
            out,
            "#EXTINF:125,Line one Line two\nhttps://example.com/api/v1/players/mion_token/media/5\n"
        );
    }

    #[test]
    fn format_m3u_entry_uses_unknown_duration_and_show_name() {
        let out = format_m3u_entry(6, "Episode", Some("Show"), None, "https://x.test", "tok");
        assert_eq!(
            out,
            "#EXTINF:-1,Episode (Show)\nhttps://x.test/api/v1/players/tok/media/6\n"
        );
    }
}
