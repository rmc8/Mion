use feed_rs::model::{Entry, Feed};
use laravel::time::Timestamp;
use url::Url;

use crate::support::auth::hash_token;

use super::{MAX_DURATION_SECONDS, ParsedEpisode, ParsedFeed};

pub(super) fn normalize_feed(feed: Feed) -> ParsedFeed {
    let title = feed
        .title
        .map(|text| text.content)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "Untitled Podcast".to_string());

    let author = feed
        .authors
        .first()
        .map(|person| person.name.trim().to_string())
        .filter(|value| !value.is_empty());

    let description = feed.description.map(|text| text.content);
    let description_plain = description.as_deref().map(strip_html_tags);

    let categories: Vec<String> = feed
        .categories
        .into_iter()
        .map(|category| category.term.trim().to_string())
        .filter(|value| !value.is_empty())
        .collect();

    let website_url = feed
        .links
        .into_iter()
        .find(|link| link.rel.as_deref().unwrap_or("alternate") == "alternate")
        .map(|link| link.href);

    let image_url = feed.logo.map(|img| img.uri).or_else(|| feed.icon.map(|img| img.uri));

    let episodes = feed.entries.into_iter().filter_map(normalize_entry).collect();

    ParsedFeed {
        title,
        author,
        description,
        description_plain,
        categories,
        website_url,
        image_url,
        language: feed.language,
        explicit: false,
        persons: Vec::new(),
        funding: Vec::new(),
        value: None,
        live_items: Vec::new(),
        episodes,
    }
}

fn normalize_entry(entry: Entry) -> Option<ParsedEpisode> {
    let (audio_url, media_type, file_size_bytes) = match extract_audio_enclosure(&entry) {
        Some(enclosure) => enclosure,
        None => extract_youtube_entry(&entry)?,
    };

    let title = entry
        .title
        .map(|text| text.content)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "Untitled Episode".to_string());

    let description = entry
        .content
        .and_then(|content| content.body)
        .or_else(|| entry.summary.map(|text| text.content));
    let description_plain = description.as_deref().map(strip_html_tags);

    let guid = if entry.id.trim().is_empty() {
        fallback_guid(&audio_url, &title)
    } else {
        entry.id.trim().to_string()
    };

    let duration_seconds = entry
        .media
        .iter()
        .find_map(|media| media.duration.map(|dur| dur.as_secs()))
        .and_then(|secs| i64::try_from(secs).ok())
        .filter(|secs| (0..=MAX_DURATION_SECONDS).contains(secs));

    let image_url = entry
        .media
        .iter()
        .find_map(|media| media.thumbnails.first().map(|thumb| thumb.image.uri.clone()));

    let published_at = entry
        .published
        .or(entry.updated)
        .and_then(|dt| Timestamp::from_second(dt.timestamp()).ok());

    Some(ParsedEpisode {
        guid,
        title,
        description,
        description_plain,
        audio_url,
        media_type,
        file_size_bytes,
        duration_seconds,
        image_url,
        published_at,
        transcript_url: None,
        transcript_type: None,
        transcript_language: None,
        chapters_url: None,
        chapters_type: None,
        soundbites: Vec::new(),
        persons: Vec::new(),
    })
}

fn extract_youtube_entry(entry: &Entry) -> Option<(String, Option<String>, Option<i64>)> {
    let mut video_id = entry
        .id
        .trim()
        .strip_prefix("yt:video:")
        .filter(|id| id.len() == 11)
        .map(ToOwned::to_owned);
    if video_id.is_none() {
        video_id = entry
            .links
            .iter()
            .find_map(|link| crate::services::youtube::video_id_from_youtube_url(&link.href));
    }
    let video_id = video_id?;
    Some((
        format!("https://www.youtube.com/watch?v={video_id}"),
        Some("video/youtube".to_string()),
        None,
    ))
}

fn extract_audio_enclosure(entry: &Entry) -> Option<(String, Option<String>, Option<i64>)> {
    for link in &entry.links {
        if link.rel.as_deref() == Some("enclosure") && Url::parse(&link.href).is_ok() {
            let size = link.length.and_then(|len| i64::try_from(len).ok());
            return Some((link.href.clone(), link.media_type.clone(), size));
        }
    }

    let mut video_candidate: Option<(String, Option<String>, Option<i64>)> = None;
    for media in &entry.media {
        for content in &media.content {
            let Some(url) = &content.url else {
                continue;
            };
            let size = content.size.and_then(|len| i64::try_from(len).ok());
            let mime = content.content_type.as_ref().map(ToString::to_string);
            let lower = mime.as_deref().unwrap_or_default().to_ascii_lowercase();
            if lower.starts_with("audio/") {
                return Some((url.to_string(), mime, size));
            }
            if video_candidate.is_none() && lower.starts_with("video/") {
                video_candidate = Some((url.to_string(), mime, size));
            }
        }
    }

    video_candidate
}

fn fallback_guid(audio_url: &str, title: &str) -> String {
    format!("mion-{}", hash_token(&format!("{audio_url}|{title}")))
}

/// Parses `HH:MM:SS`, `MM:SS`, or plain seconds into a bounded duration in seconds.
#[must_use]
pub fn parse_duration_seconds(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let total = match trimmed.split(':').collect::<Vec<_>>().as_slice() {
        [secs] => secs.parse::<i64>().ok()?,
        [mins, secs] => {
            let m = mins.parse::<i64>().ok()?;
            let s = secs.parse::<i64>().ok()?;
            m.checked_mul(60)?.checked_add(s)?
        }
        [hours, mins, secs] => {
            let h = hours.parse::<i64>().ok()?;
            let m = mins.parse::<i64>().ok()?;
            let s = secs.parse::<i64>().ok()?;
            h.checked_mul(3600)?.checked_add(m.checked_mul(60)?)?.checked_add(s)?
        }
        _ => return None,
    };

    (0..=MAX_DURATION_SECONDS).contains(&total).then_some(total)
}

/// Removes HTML tags, decodes common entities, and preserves paragraph/line breaks
/// for readable plain-text display and search.
#[must_use]
pub fn strip_html_tags(input: &str) -> String {
    let mut raw = String::with_capacity(input.len());
    let mut inside_tag = false;
    let mut tag_buf = String::new();

    for ch in input.chars() {
        match ch {
            '<' => {
                inside_tag = true;
                tag_buf.clear();
            }
            '>' if inside_tag => {
                inside_tag = false;
                let tag = tag_buf.trim().to_ascii_lowercase();
                let name = tag.split_whitespace().next().unwrap_or("").trim_end_matches('/');
                if name == "br"
                    || matches!(
                        name,
                        "/p" | "/div" | "/li" | "/h1" | "/h2" | "/h3" | "/h4" | "/h5" | "/h6" | "/blockquote" | "/tr"
                    )
                {
                    raw.push('\n');
                } else if name == "li" {
                    raw.push_str("• ");
                } else {
                    raw.push(' ');
                }
            }
            _ if inside_tag => tag_buf.push(ch),
            '\r' => {}
            _ => raw.push(ch),
        }
    }

    let decoded = decode_html_entities(&raw);
    let mut lines: Vec<String> = Vec::new();
    let mut empty_run = 0usize;

    for line in decoded.split('\n') {
        let normalized = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if normalized.is_empty() {
            if !lines.is_empty() && empty_run < 1 {
                lines.push(String::new());
                empty_run += 1;
            }
        } else {
            empty_run = 0;
            lines.push(normalized);
        }
    }

    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }

    lines.join("\n")
}

fn decode_html_entities(input: &str) -> String {
    input
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}
