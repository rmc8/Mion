use std::collections::HashSet;

use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use laravel::config::Section;
use laravel::prelude::*;
use serde_json::json;

use crate::config::mion::Mion;
use crate::http::handlers::podcasts;
use crate::models::{Podcast, Subscription, User};
use crate::support::api_error::ApiError;

#[laravel::input]
#[validate(authenticated)]
pub struct ImportOpmlRequest {
    #[validate(required, max_length(2_000_000))]
    pub opml: String,
}

pub async fn export(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let subs = Subscription::query()
        .filter(Subscription::user_id.eq(user.id) & Subscription::deleted_at.is_null())
        .get()
        .await?;

    let podcast_ids: Vec<u64> = subs.iter().map(|s| s.podcast_id).collect();
    let podcasts = if podcast_ids.is_empty() {
        Vec::new()
    } else {
        Podcast::query()
            .filter(Podcast::id.is_in(podcast_ids))
            .order_by(Podcast::title.asc())
            .get()
            .await?
    };

    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <opml version=\"2.0\">\n\
           <head>\n\
             <title>Mion Subscriptions</title>\n\
           </head>\n\
           <body>\n",
    );

    for podcast in podcasts {
        use std::fmt::Write as _;

        let title = escape_xml(&podcast.title);
        let rss_url = escape_xml(&podcast.rss_url);
        let html_url = podcast.website_url.as_deref().map_or_else(String::new, escape_xml);
        let _ = writeln!(
            xml,
            "    <outline type=\"rss\" text=\"{title}\" title=\"{title}\" xmlUrl=\"{rss_url}\" htmlUrl=\"{html_url}\" />"
        );
    }

    xml.push_str("  </body>\n</opml>\n");

    let mut response = (StatusCode::OK, xml).into_response();
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/xml; charset=utf-8"));
    response.headers_mut().insert(
        CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"mion-subscriptions.opml\""),
    );
    Ok(response)
}

pub async fn import(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Valid(input): Valid<ImportOpmlRequest>,
) -> laravel::Result<Response> {
    if !user.can_subscribe() {
        return Ok(ApiError::forbidden("Guest accounts cannot subscribe to podcasts.").into_response());
    }
    let urls = extract_opml_xml_urls(&input.opml);
    if urls.is_empty() {
        return Ok(ApiError::bad_request("No RSS feed URLs found in OPML.").into_response());
    }

    let existing_subs = Subscription::query()
        .filter(Subscription::user_id.eq(user.id) & Subscription::deleted_at.is_null())
        .get()
        .await?;
    let existing_ids: Vec<u64> = existing_subs.iter().map(|s| s.podcast_id).collect();
    let existing_urls: HashSet<String> = if existing_ids.is_empty() {
        HashSet::new()
    } else {
        Podcast::query()
            .filter(Podcast::id.is_in(existing_ids))
            .get()
            .await?
            .into_iter()
            .map(|p| p.rss_url)
            .collect()
    };

    let mut imported = 0usize;
    let mut already_subscribed = 0usize;
    let mut failed: Vec<serde_json::Value> = Vec::new();

    for url in &urls {
        if existing_urls.contains(url) {
            already_subscribed += 1;
            continue;
        }

        match podcasts::subscribe_url_for_user(user.id, url, mion.allow_private_urls).await? {
            Ok(_) => imported += 1,
            Err(err) => failed.push(json!({
                "rss_url": url,
                "error": err.to_string(),
            })),
        }
    }

    Ok(Json(json!({
        "total": urls.len(),
        "imported": imported,
        "already_subscribed": already_subscribed,
        "failed": failed,
    }))
    .into_response())
}

#[must_use]
pub fn extract_opml_xml_urls(xml: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut results = Vec::new();
    let lower = xml.to_ascii_lowercase();
    let mut cursor = 0usize;

    while let Some(rel) = lower[cursor..].find("xmlurl=") {
        let start = cursor + rel + "xmlurl=".len();
        let rest = &xml[start..];
        let mut chars = rest.chars();
        let Some(quote) = chars.next() else { break };
        if quote != '"' && quote != '\'' {
            cursor = start;
            continue;
        }
        let value_start = start + quote.len_utf8();
        if let Some(end_rel) = xml[value_start..].find(quote) {
            let raw = &xml[value_start..value_start + end_rel];
            let decoded = unescape_xml(raw).trim().to_string();
            if !decoded.is_empty() && seen.insert(decoded.clone()) {
                results.push(decoded);
            }
            cursor = value_start + end_rel + quote.len_utf8();
        } else {
            break;
        }
    }

    results
}

fn escape_xml(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn unescape_xml(input: &str) -> String {
    input
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_opml_xml_urls_handles_quotes_entities_and_dedup() {
        let sample = r#"
        <opml version="2.0">
          <body>
            <outline text="Show A" xmlUrl="https://example.com/a.xml?x=1&amp;y=2" />
            <outline text="Show B" xmlurl='https://example.com/b.xml' />
            <outline text="Dup A" xmlUrl="https://example.com/a.xml?x=1&amp;y=2" />
          </body>
        </opml>"#;

        assert_eq!(
            extract_opml_xml_urls(sample),
            vec![
                "https://example.com/a.xml?x=1&y=2".to_string(),
                "https://example.com/b.xml".to_string(),
            ]
        );
    }

    #[test]
    fn escape_xml_escapes_special_chars() {
        assert_eq!(escape_xml("A & <B> \"C\""), "A &amp; &lt;B&gt; &quot;C&quot;");
    }
}
