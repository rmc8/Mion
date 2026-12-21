use std::fmt::Write as _;

use laravel::http::{StatusCode, header};
use laravel::prelude::*;

use crate::models::{Podcast, Subscription, User};
use crate::support::api_error::ApiError;

/// Returns a Kodi-compatible `episode.nfo` for an accessible episode.
///
/// # Errors
///
/// Returns a database error if a lookup fails.
pub async fn episode(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let Some(episode) = crate::http::handlers::transcripts::accessible_episode(user.id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    let podcast = Podcast::find(episode.podcast_id).await?;

    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<episodedetails>\n");
    write_tag(&mut xml, "title", &episode.title);
    if let Some(podcast) = podcast.as_ref() {
        write_tag(&mut xml, "showtitle", &podcast.title);
    }
    if let Some(season) = episode.season_number {
        write_tag(&mut xml, "season", &season.to_string());
    }
    if let Some(number) = episode.episode_number {
        write_tag(&mut xml, "episode", &number.to_string());
    }
    write_tag(
        &mut xml,
        "plot",
        episode.description_plain.as_deref().unwrap_or_default(),
    );
    if let Some(published) = episode.published_at
        && let Some(date) = chrono::DateTime::from_timestamp(published.as_second(), 0)
    {
        write_tag(&mut xml, "aired", &date.format("%Y-%m-%d").to_string());
    }
    if let Some(seconds) = episode.duration_seconds
        && seconds > 0
    {
        let hours = seconds / 3600;
        let minutes = (seconds % 3600) / 60;
        let secs = seconds % 60;
        write_tag(&mut xml, "duration", &format!("{hours:02}:{minutes:02}:{secs:02}"));
    }
    if let Some(image) = episode.image_url.as_deref() {
        write_tag(&mut xml, "thumb", image);
    }
    write_tag(&mut xml, "uniqueid", &format!("mion-{}", episode.id));
    xml.push_str("</episodedetails>\n");

    Ok(nfo_response(xml, &format!("episode-{}.nfo", episode.id)))
}

/// Returns a Kodi-compatible `tvshow.nfo` for an accessible podcast.
///
/// # Errors
///
/// Returns a database error if a lookup fails.
pub async fn podcast(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Response> {
    let subscribed = Subscription::first_where(
        Subscription::user_id.eq(user.id) & Subscription::podcast_id.eq(id) & Subscription::deleted_at.is_null(),
    )
    .await?
    .is_some();
    let Some(podcast) = Podcast::find(id).await? else {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    };
    if !subscribed {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    }

    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<tvshow>\n");
    write_tag(&mut xml, "title", &podcast.title);
    if let Some(author) = podcast.author.as_deref() {
        write_tag(&mut xml, "studio", author);
    }
    write_tag(
        &mut xml,
        "plot",
        podcast.description_plain.as_deref().unwrap_or_default(),
    );
    if let Some(image) = podcast.image_url.as_deref() {
        write_tag(&mut xml, "thumb", image);
    }
    write_tag(&mut xml, "uniqueid", &podcast.rss_url);
    xml.push_str("</tvshow>\n");

    Ok(nfo_response(xml, "tvshow.nfo"))
}

#[allow(clippy::needless_pass_by_value)]
fn nfo_response(xml: String, filename: &str) -> Response {
    let mut response = (StatusCode::OK, xml).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        http::HeaderValue::from_static("application/xml; charset=utf-8"),
    );
    if let Ok(value) = format!("attachment; filename=\"{filename}\"").parse() {
        response.headers_mut().insert(header::CONTENT_DISPOSITION, value);
    }
    response
}

fn write_tag(xml: &mut String, name: &str, value: &str) {
    let _ = writeln!(xml, "  <{name}>{}</{name}>", escape_xml(value));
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
        assert_eq!(escape_xml("A & <B> \"C\""), "A &amp; &lt;B&gt; &quot;C&quot;");
    }

    #[test]
    fn write_tag_wraps_escaped_value() {
        let mut xml = String::new();
        write_tag(&mut xml, "title", "News & Notes");
        assert_eq!(xml, "  <title>News &amp; Notes</title>\n");
    }
}
