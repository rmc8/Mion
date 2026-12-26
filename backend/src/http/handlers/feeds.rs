use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use laravel::config::Section;
use laravel::http::header;
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::config::mion::Mion;
use crate::http::handlers::media;
use crate::models::{
    ApiKey, Episode, EpisodeFile, PROCESSING_PASS_THROUGH, Podcast, PodcastTag, StashItem, Subscription, Tag, User,
};
use crate::support::api_error::ApiError;
use crate::support::auth::{API_KEY_PREFIX, GeneratedToken, generate_token, hash_token};

const FEED_KEY_NAME: &str = "Downloaded episodes feed";
const MAX_FEED_ITEMS: usize = 100;

#[laravel::query]
pub struct DownloadedQuery {
    pub podcast_id: Option<u64>,
    pub tag_id: Option<u64>,
}

/// Resolves the podcast ids a downloaded feed filter should include.
/// Returns `None` when the feed is unfiltered.
async fn filter_podcast_ids(
    user_id: u64,
    query: &DownloadedQuery,
) -> laravel::Result<Result<Option<HashSet<u64>>, ApiError>> {
    let mut allowed: Option<HashSet<u64>> = query.podcast_id.map(|id| HashSet::from([id]));
    if let Some(tag_id) = query.tag_id {
        let Some(tag) = Tag::first_where(Tag::id.eq(tag_id) & Tag::user_id.eq(user_id)).await? else {
            return Ok(Err(ApiError::not_found("Tag not found.")));
        };
        let tagged: HashSet<u64> = PodcastTag::query()
            .filter(PodcastTag::tag_id.eq(tag.id))
            .get()
            .await?
            .into_iter()
            .map(|link| link.podcast_id)
            .collect();
        allowed = Some(match allowed {
            Some(current) => current.intersection(&tagged).copied().collect(),
            None => tagged,
        });
    }
    Ok(Ok(allowed))
}

pub(crate) fn request_origin(request: &Request) -> String {
    let proto = request
        .header("x-forwarded-proto")
        .map(str::trim)
        .filter(|value| value.eq_ignore_ascii_case("https"))
        .map_or("http", |_| "https");
    let host = request
        .header("x-forwarded-host")
        .or_else(|| request.header("host"))
        .map(str::trim)
        .filter(|value| {
            !value.is_empty()
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b':' | b'[' | b']'))
        })
        .unwrap_or("localhost:8000");
    format!("{proto}://{host}")
}

pub(crate) async fn user_for_feed_token(token: &str) -> laravel::Result<Option<User>> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let key_hash = hash_token(trimmed);
    let Some(api_key) = ApiKey::first_where(ApiKey::key_hash.eq(key_hash) & ApiKey::revoked_at.is_null()).await? else {
        return Ok(None);
    };
    if api_key.is_expired(laravel::now().timestamp().as_second()) {
        return Ok(None);
    }
    let Some(user) = User::find(api_key.user_id).await? else {
        return Ok(None);
    };
    if user.is_disabled() {
        return Ok(None);
    }
    Ok(Some(user))
}

/// Rotates a named per-user API key and returns the new plaintext token.
pub(crate) async fn rotate_named_key(user_id: u64, name: &str) -> laravel::Result<GeneratedToken> {
    let token = generate_token(API_KEY_PREFIX);
    let now = laravel::now();
    let existing = ApiKey::query()
        .filter(ApiKey::user_id.eq(user_id) & ApiKey::name.eq(name) & ApiKey::revoked_at.is_null())
        .get()
        .await?;
    for mut key in existing {
        update!(key {
            revoked_at: Some(now.clone())
        })
        .await?;
    }
    create!(ApiKey {
        user_id,
        name,
        key_prefix: &token.prefix,
        key_hash: &token.hash,
    })
    .await?;
    Ok(token)
}

/// Issues a dedicated API key for the personal downloaded-episodes RSS feed.
///
/// # Errors
///
/// Returns a database error if key creation fails.
pub async fn issue_token(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Response> {
    let token = rotate_named_key(user.id, FEED_KEY_NAME).await?;
    let origin = request_origin(&request);
    Ok(Json(serde_json::json!({
        "feed_url": format!("{origin}/api/v1/feeds/downloaded/{}.xml", token.plaintext),
    }))
    .into_response())
}

/// Serves the downloaded-episodes RSS feed for a feed token.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn downloaded(
    Params(filename): Params<String>,
    Query(query): Query<DownloadedQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let token = filename.trim_end_matches(".xml");
    let Some(user) = user_for_feed_token(token).await? else {
        return Ok(ApiError::not_found("Feed not found.").into_response());
    };
    let allowed_podcast_ids = match filter_podcast_ids(user.id, &query).await? {
        Ok(ids) => ids,
        Err(error) => return Ok(error.into_response()),
    };

    let subs = Subscription::query()
        .filter(Subscription::user_id.eq(user.id) & Subscription::deleted_at.is_null())
        .get()
        .await?;
    let podcast_ids: Vec<u64> = subs.iter().map(|sub| sub.podcast_id).collect();

    let podcasts: HashMap<u64, Podcast> = Podcast::query()
        .filter(Podcast::id.is_in(podcast_ids.clone()))
        .get()
        .await?
        .into_iter()
        .map(|podcast| (podcast.id, podcast))
        .collect();

    let episodes: HashMap<u64, Episode> = Episode::query()
        .filter(Episode::podcast_id.is_in(podcast_ids))
        .get()
        .await?
        .into_iter()
        .map(|episode| (episode.id, episode))
        .collect();

    let files = EpisodeFile::query()
        .filter(EpisodeFile::deleted_at.is_null())
        .order_by(EpisodeFile::downloaded_at.desc())
        .order_by(EpisodeFile::id.desc())
        .get()
        .await?;

    let mut entries: Vec<(&EpisodeFile, &Episode)> = Vec::new();
    for file in &files {
        if entries.len() >= MAX_FEED_ITEMS {
            break;
        }
        if let Some(episode) = episodes.get(&file.episode_id) {
            if allowed_podcast_ids
                .as_ref()
                .is_some_and(|allowed| !allowed.contains(&episode.podcast_id))
            {
                continue;
            }
            if let Some(podcast) = podcasts.get(&episode.podcast_id)
                && podcast.processed_feed_only
                && podcast.processing_mode != PROCESSING_PASS_THROUGH
                && episode.processed_at.is_none()
            {
                continue;
            }
            entries.push((file, episode));
        }
    }

    let remaining = MAX_FEED_ITEMS.saturating_sub(entries.len());
    let stash_items: Vec<StashItem> = if remaining == 0 || allowed_podcast_ids.is_some() {
        Vec::new()
    } else {
        StashItem::query()
            .filter(
                StashItem::user_id.eq(user.id)
                    & StashItem::status.eq("completed")
                    & StashItem::local_path.is_not_null(),
            )
            .order_by(StashItem::created_at.desc())
            .order_by(StashItem::id.desc())
            .limit(u64::try_from(remaining).unwrap_or(u64::MAX))
            .get()
            .await?
    };
    let stash_refs: Vec<&StashItem> = stash_items.iter().collect();
    let xml = render_feed(
        &user,
        &request_origin(&request),
        token,
        &entries,
        &podcasts,
        &stash_refs,
    );
    let mut response = xml.into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        "application/rss+xml; charset=utf-8"
            .parse()
            .unwrap_or_else(|_| header::HeaderValue::from_static("application/rss+xml; charset=utf-8")),
    );
    Ok(response)
}

/// Streams a completed stash item using the feed token for authentication.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn stash_media(
    Params((filename, item_id)): Params<(String, u64)>,
    mion: Section<Mion>,
    request: Request,
) -> laravel::Result<Response> {
    let token = filename.trim_end_matches(".xml");
    let Some(user) = user_for_feed_token(token).await? else {
        return Ok(ApiError::not_found("Feed not found.").into_response());
    };
    let Some(item) = StashItem::first_where(
        StashItem::id.eq(item_id) & StashItem::user_id.eq(user.id) & StashItem::status.eq("completed"),
    )
    .await?
    else {
        return Ok(ApiError::not_found("Stash media not found.").into_response());
    };
    let Some(local_path) = item.local_path.as_deref() else {
        return Ok(ApiError::not_found("Stash media not found.").into_response());
    };
    media::serve_stored_media(
        &mion,
        local_path,
        item.mime_type.as_deref().unwrap_or("audio/mpeg"),
        &request,
    )
    .await
}

/// Streams a downloaded episode using the feed token for authentication.
///
/// # Errors
///
/// Returns a database error if lookups fail.
pub async fn media(
    Params((filename, episode_id)): Params<(String, u64)>,
    mion: Section<Mion>,
    request: Request,
) -> laravel::Result<Response> {
    let token = filename.trim_end_matches(".xml");
    let Some(user) = user_for_feed_token(token).await? else {
        return Ok(ApiError::not_found("Feed not found.").into_response());
    };
    media::stream_episode_for_user(user.id, episode_id, &mion, request).await
}

fn render_feed(
    user: &User,
    origin: &str,
    token: &str,
    entries: &[(&EpisodeFile, &Episode)],
    podcasts: &HashMap<u64, Podcast>,
    stash_items: &[&StashItem],
) -> String {
    let title = escape_xml(&format!("{} - Mion downloaded episodes", user.name));
    let self_url = escape_xml(&format!("{origin}/api/v1/feeds/downloaded/{token}.xml"));
    let link = escape_xml(origin);
    let mut xml = String::new();
    let _ = writeln!(xml, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    let _ = writeln!(
        xml,
        "<rss version=\"2.0\" xmlns:atom=\"http://www.w3.org/2005/Atom\" xmlns:itunes=\"http://www.itunes.com/dtds/podcast-1.0.dtd\">"
    );
    let _ = writeln!(xml, "  <channel>");
    let _ = writeln!(xml, "    <title>{title}</title>");
    let _ = writeln!(xml, "    <link>{link}</link>");
    let _ = writeln!(xml, "    <description>{title}</description>");
    let _ = writeln!(xml, "    <language>ja</language>");
    let _ = writeln!(
        xml,
        "    <atom:link href=\"{self_url}\" rel=\"self\" type=\"application/rss+xml\" />"
    );

    for (file, episode) in entries {
        let podcast = podcasts.get(&episode.podcast_id);
        let enclosure = escape_xml(&format!(
            "{origin}/api/v1/feeds/downloaded/{token}/media/{}",
            episode.id
        ));
        let mime = file
            .mime_type
            .as_deref()
            .or(episode.media_type.as_deref())
            .unwrap_or("audio/mpeg");
        let guid = escape_xml(&episode.guid);
        let episode_title = escape_xml(&episode.title);
        let description = escape_xml(episode.description_plain.as_deref().unwrap_or_default());
        let image = episode
            .image_url
            .as_deref()
            .or_else(|| podcast.and_then(|value| value.image_url.as_deref()))
            .map(escape_xml)
            .unwrap_or_default();
        let pub_date = episode
            .published_at
            .or(Some(file.downloaded_at))
            .and_then(|ts| chrono::DateTime::from_timestamp(ts.as_second(), 0))
            .map(|date| date.to_rfc2822())
            .unwrap_or_default();

        let _ = writeln!(xml, "    <item>");
        let _ = writeln!(xml, "      <title>{episode_title}</title>");
        let _ = writeln!(xml, "      <guid isPermaLink=\"false\">{guid}</guid>");
        let _ = writeln!(xml, "      <description>{description}</description>");
        if !pub_date.is_empty() {
            let _ = writeln!(xml, "      <pubDate>{pub_date}</pubDate>");
        }
        if let Some(podcast) = podcast {
            let _ = writeln!(
                xml,
                "      <itunes:author>{}</itunes:author>",
                escape_xml(&podcast.title)
            );
            let _ = writeln!(xml, "      <itunes:show>{}</itunes:show>", escape_xml(&podcast.title));
        }
        if let Some(seconds) = episode.duration_seconds
            && seconds > 0
        {
            let _ = writeln!(xml, "      <itunes:duration>{seconds}</itunes:duration>");
        }
        if !image.is_empty() {
            let _ = writeln!(xml, "      <itunes:image href=\"{image}\" />");
        }
        let _ = writeln!(
            xml,
            "      <enclosure url=\"{enclosure}\" length=\"{}\" type=\"{}\" />",
            file.file_size_bytes.max(0),
            escape_xml(mime)
        );
        let _ = writeln!(xml, "    </item>");
    }

    for item in stash_items {
        let enclosure = escape_xml(&format!("{origin}/api/v1/feeds/downloaded/{token}/stash/{}", item.id));
        let title = escape_xml(&item.title);
        let description = escape_xml(&format!("Stashed from {}", item.url));
        let pub_date = chrono::DateTime::from_timestamp(item.created_at.as_second(), 0)
            .map(|date| date.to_rfc2822())
            .unwrap_or_default();
        let _ = writeln!(xml, "    <item>");
        let _ = writeln!(xml, "      <title>{title}</title>");
        let _ = writeln!(xml, "      <guid isPermaLink=\"false\">mion-stash-{}</guid>", item.id);
        let _ = writeln!(xml, "      <description>{description}</description>");
        if !pub_date.is_empty() {
            let _ = writeln!(xml, "      <pubDate>{pub_date}</pubDate>");
        }
        let _ = writeln!(xml, "      <itunes:author>{}</itunes:author>", escape_xml(&user.name));
        let _ = writeln!(
            xml,
            "      <enclosure url=\"{enclosure}\" length=\"{}\" type=\"{}\" />",
            item.file_size_bytes.max(0),
            escape_xml(item.mime_type.as_deref().unwrap_or("audio/mpeg"))
        );
        let _ = writeln!(xml, "    </item>");
    }

    let _ = writeln!(xml, "  </channel>");
    let _ = writeln!(xml, "</rss>");
    xml
}

fn escape_xml(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_xml_escapes_special_chars() {
        assert_eq!(escape_xml("A & <B>"), "A &amp; &lt;B&gt;");
    }

    #[test]
    fn request_origin_prefers_forwarded_headers() {
        let http_request = http::Request::builder()
            .header("host", "local:8000")
            .header("x-forwarded-proto", "https")
            .body(axum::body::Body::empty())
            .expect("request should build");
        let request = Request::from_http(http_request);
        assert_eq!(request_origin(&request), "https://local:8000");
    }

    #[test]
    fn request_origin_ignores_invalid_forwarded_values() {
        let http_request = http::Request::builder()
            .header("host", "local:8000")
            .header("x-forwarded-proto", "javascript")
            .body(axum::body::Body::empty())
            .expect("request should build");
        let request = Request::from_http(http_request);
        assert_eq!(request_origin(&request), "http://local:8000");

        let http_request = http::Request::builder()
            .header("host", "evil.example/path")
            .body(axum::body::Body::empty())
            .expect("request should build");
        let request = Request::from_http(http_request);
        assert_eq!(request_origin(&request), "http://localhost:8000");
    }
}
