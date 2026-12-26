mod extensions;
mod fetch;
mod normalize;
mod podcast2;

use std::time::Duration;

use feed_rs::parser;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::support::ssrf::SsrfError;

pub use fetch::fetch_feed;
pub use normalize::{parse_duration_seconds, strip_html_tags};

use extensions::{extract_chapters_map, extract_transcript_map};
use normalize::normalize_feed;
use podcast2::extract_podcast2_meta;

pub(super) const FEED_TIMEOUT: Duration = Duration::from_secs(15);
pub(super) const MAX_REDIRECTS: usize = 5;
pub(super) const MAX_FEED_BYTES: usize = 10 * 1024 * 1024;
pub(super) const MAX_DURATION_SECONDS: i64 = 7 * 24 * 3600;
pub(super) const USER_AGENT: &str = "Mion/0.1 (+https://github.com/mion)";

#[derive(Debug, Error)]
pub enum FeedError {
    #[error(transparent)]
    Ssrf(#[from] SsrfError),
    #[error("failed to build HTTP client: {0}")]
    ClientBuild(#[source] reqwest::Error),
    #[error("failed to fetch feed: {0}")]
    Request(#[source] reqwest::Error),
    #[error("feed returned HTTP {0}")]
    HttpStatus(u16),
    #[error("too many redirects while fetching feed")]
    TooManyRedirects,
    #[error("feed redirect is missing a Location header")]
    MissingRedirectLocation,
    #[error("feed response exceeds maximum size of {MAX_FEED_BYTES} bytes")]
    ResponseTooLarge,
    #[error("failed to parse feed XML: {0}")]
    Parse(String),
    #[error("{0}")]
    Source(String),
}

#[derive(Debug, Clone)]
pub struct ParsedFeed {
    pub title: String,
    pub author: Option<String>,
    pub description: Option<String>,
    pub description_plain: Option<String>,
    pub categories: Vec<String>,
    pub website_url: Option<String>,
    pub image_url: Option<String>,
    pub language: Option<String>,
    pub explicit: bool,
    pub persons: Vec<Person>,
    pub funding: Vec<Funding>,
    pub value: Option<ValueInfo>,
    pub live_items: Vec<LiveItem>,
    pub episodes: Vec<ParsedEpisode>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Person {
    pub name: String,
    pub role: Option<String>,
    pub group: Option<String>,
    pub img: Option<String>,
    pub href: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Funding {
    pub url: String,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ValueRecipient {
    pub name: Option<String>,
    #[serde(rename = "type")]
    pub recipient_type: Option<String>,
    pub address: Option<String>,
    pub split: Option<i64>,
    pub custom_key: Option<String>,
    pub custom_value: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ValueInfo {
    #[serde(rename = "type")]
    pub value_type: Option<String>,
    pub method: Option<String>,
    pub suggested: Option<String>,
    #[serde(default)]
    pub recipients: Vec<ValueRecipient>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LiveItem {
    #[serde(default)]
    pub guid: String,
    pub title: Option<String>,
    pub status: Option<String>,
    pub start: Option<String>,
    pub end: Option<String>,
    pub content_link: Option<String>,
    pub image: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Soundbite {
    pub start_time: f64,
    pub duration: f64,
    pub title: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ParsedEpisode {
    pub guid: String,
    pub title: String,
    pub description: Option<String>,
    pub description_plain: Option<String>,
    pub audio_url: String,
    pub media_type: Option<String>,
    pub file_size_bytes: Option<i64>,
    pub duration_seconds: Option<i64>,
    pub image_url: Option<String>,
    pub published_at: Option<Timestamp>,
    pub transcript_url: Option<String>,
    pub transcript_type: Option<String>,
    pub transcript_language: Option<String>,
    pub chapters_url: Option<String>,
    pub chapters_type: Option<String>,
    pub soundbites: Vec<Soundbite>,
    pub persons: Vec<Person>,
}

#[derive(Debug)]
pub enum FetchOutcome {
    NotModified,
    Fetched {
        feed: Box<ParsedFeed>,
        final_url: String,
        moved_to_url: Option<String>,
        etag: Option<String>,
        last_modified: Option<String>,
    },
}

/// Parses RSS/Atom XML bytes into a normalized `ParsedFeed`.
///
/// Uses `feed-rs = "=2.3.1"` because `3.0.0` drops `<enclosure>` when `<media:content>` is also present.
///
/// # Errors
///
/// Returns `FeedError::Parse` if `feed-rs` rejects the XML.
pub fn parse_feed_bytes(bytes: &[u8]) -> Result<ParsedFeed, FeedError> {
    let feed = parser::parse(bytes).map_err(|err| FeedError::Parse(err.to_string()))?;
    let mut parsed = normalize_feed(feed);
    let transcripts = extract_transcript_map(bytes);
    if !transcripts.is_empty() {
        for episode in &mut parsed.episodes {
            if let Some(meta) = transcripts.get(&episode.guid) {
                episode.transcript_url = Some(meta.url.clone());
                episode.transcript_type = meta.media_type.clone();
                episode.transcript_language = meta.language.clone();
            }
        }
    }
    let chapters = extract_chapters_map(bytes);
    if !chapters.is_empty() {
        for episode in &mut parsed.episodes {
            if let Some(meta) = chapters.get(&episode.guid) {
                episode.chapters_url = Some(meta.url.clone());
                episode.chapters_type = meta.media_type.clone();
            }
        }
    }
    let p2 = extract_podcast2_meta(bytes);
    parsed.persons = p2.persons;
    parsed.funding = p2.funding;
    parsed.value = p2.value;
    parsed.live_items = p2.live_items;
    for episode in &mut parsed.episodes {
        if let Some(persons) = p2.entry_persons.get(&episode.guid) {
            episode.persons = persons.clone();
        }
        if let Some(soundbites) = p2.entry_soundbites.get(&episode.guid) {
            episode.soundbites = soundbites.clone();
        }
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_feed_bytes_should_keep_enclosure_when_media_content_is_present() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0" xmlns:media="http://search.yahoo.com/mrss/">
          <channel>
            <title>Mion Test Show</title>
            <description><![CDATA[<p>Hello <b>world</b></p>]]></description>
            <item>
              <guid>ep-1</guid>
              <title>Episode 1</title>
              <enclosure url="https://cdn.example.com/ep1.mp3" length="12345" type="audio/mpeg" />
              <media:content url="https://cdn.example.com/ep1-alt.mp3" type="audio/mpeg" />
            </item>
          </channel>
        </rss>"#;

        let feed = parse_feed_bytes(xml.as_bytes()).expect("valid rss should parse");
        assert_eq!(feed.title, "Mion Test Show");
        assert_eq!(feed.description_plain.as_deref(), Some("Hello world"));
        assert_eq!(feed.episodes.len(), 1);
        assert_eq!(feed.episodes[0].audio_url, "https://cdn.example.com/ep1.mp3");
        assert_eq!(feed.episodes[0].file_size_bytes, Some(12345));
    }

    #[test]
    fn parse_feed_bytes_should_fall_back_to_audio_media_content_without_enclosure() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0" xmlns:media="http://search.yahoo.com/mrss/">
          <channel>
            <title>Media Only Show</title>
            <item>
              <guid>ep-2</guid>
              <title>Episode 2</title>
              <media:content url="https://cdn.example.com/ep2.mp3" type="audio/mpeg" />
            </item>
          </channel>
        </rss>"#;

        let feed = parse_feed_bytes(xml.as_bytes()).expect("valid rss should parse");
        assert_eq!(feed.episodes.len(), 1);
        assert_eq!(feed.episodes[0].audio_url, "https://cdn.example.com/ep2.mp3");
    }

    #[test]
    fn parse_feed_bytes_should_support_video_enclosures_and_youtube_atom() {
        let rss = r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0" xmlns:media="http://search.yahoo.com/mrss/">
          <channel>
            <title>Video Show</title>
            <item>
              <guid>vid-1</guid>
              <title>Video Episode</title>
              <media:content url="https://cdn.example.com/ep.mp4" type="video/mp4" />
            </item>
          </channel>
        </rss>"#;
        let feed = parse_feed_bytes(rss.as_bytes()).expect("valid rss should parse");
        assert_eq!(feed.episodes.len(), 1);
        assert_eq!(feed.episodes[0].audio_url, "https://cdn.example.com/ep.mp4");
        assert_eq!(feed.episodes[0].media_type.as_deref(), Some("video/mp4"));

        let atom = r#"<?xml version="1.0" encoding="UTF-8"?>
        <feed xmlns:yt="http://www.youtube.com/xml/schemas/2015" xmlns="http://www.w3.org/2005/Atom">
          <title>Channel</title>
          <entry>
            <id>yt:video:dQw4w9WgXcQ</id>
            <yt:videoId>dQw4w9WgXcQ</yt:videoId>
            <title>Episode</title>
            <link rel="alternate" href="https://www.youtube.com/watch?v=dQw4w9WgXcQ" />
          </entry>
        </feed>"#;
        let feed = parse_feed_bytes(atom.as_bytes()).expect("valid atom should parse");
        assert_eq!(feed.episodes.len(), 1);
        assert_eq!(
            feed.episodes[0].audio_url,
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        );
        assert_eq!(feed.episodes[0].media_type.as_deref(), Some("video/youtube"));
    }

    #[test]
    fn parse_duration_seconds_should_handle_common_formats_and_reject_invalid() {
        assert_eq!(parse_duration_seconds("90"), Some(90));
        assert_eq!(parse_duration_seconds("12:34"), Some(754));
        assert_eq!(parse_duration_seconds("01:02:03"), Some(3723));
        assert_eq!(parse_duration_seconds("-5"), None);
        assert_eq!(parse_duration_seconds(""), None);
    }

    #[test]
    fn parse_feed_bytes_should_extract_podcast_transcript_metadata() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0" xmlns:podcast="https://podcastindex.org/namespace/1.0">
          <channel>
            <title>Transcript Show</title>
            <item>
              <guid>ep-1</guid>
              <title>Episode 1</title>
              <enclosure url="https://cdn.example.com/ep1.mp3" type="audio/mpeg" />
              <podcast:transcript url="https://cdn.example.com/ep1.vtt" type="text/vtt" language="ja" />
              <podcast:transcript url="https://cdn.example.com/ep1.json" type="application/json" language="ja" />
            </item>
          </channel>
        </rss>"#;

        let feed = parse_feed_bytes(xml.as_bytes()).expect("valid rss should parse");
        assert_eq!(feed.episodes.len(), 1);
        assert_eq!(
            feed.episodes[0].transcript_url.as_deref(),
            Some("https://cdn.example.com/ep1.json")
        );
        assert_eq!(feed.episodes[0].transcript_type.as_deref(), Some("application/json"));
        assert_eq!(feed.episodes[0].transcript_language.as_deref(), Some("ja"));
    }

    #[test]
    fn parse_feed_bytes_should_extract_podcasting2_extensions() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0" xmlns:podcast="https://podcastindex.org/namespace/1.0">
          <channel>
            <title>P2 Show</title>
            <podcast:person role="host" group="cast" href="https://example.com/host" img="https://example.com/host.jpg">Alice</podcast:person>
            <podcast:funding url="https://example.com/support">Support us</podcast:funding>
            <podcast:value type="lightning" method="keysend" suggested="0.00000005000">
              <podcast:valueRecipient name="Alice" type="node" address="abc" split="100" customKey="k" customValue="v" />
            </podcast:value>
            <podcast:liveItem status="live" start="2026-01-01T00:00:00Z" end="2026-01-01T01:00:00Z">
              <guid>live-1</guid>
              <title>Live Stream</title>
              <enclosure url="https://example.com/live.mp3" type="audio/mpeg" />
            </podcast:liveItem>
            <item>
              <guid>ep-1</guid>
              <title>Episode 1</title>
              <enclosure url="https://example.com/ep1.mp3" type="audio/mpeg" />
              <podcast:person role="guest">Bob</podcast:person>
              <podcast:soundbite startTime="12.5" duration="30">Intro</podcast:soundbite>
            </item>
          </channel>
        </rss>"#;

        let feed = parse_feed_bytes(xml.as_bytes()).expect("valid rss should parse");
        assert_eq!(feed.persons.len(), 1);
        assert_eq!(feed.persons[0].name, "Alice");
        assert_eq!(feed.persons[0].role.as_deref(), Some("host"));
        assert_eq!(feed.persons[0].href.as_deref(), Some("https://example.com/host"));
        assert_eq!(feed.funding.len(), 1);
        assert_eq!(feed.funding[0].url, "https://example.com/support");
        assert_eq!(feed.funding[0].message.as_deref(), Some("Support us"));
        let value = feed.value.as_ref().expect("value block");
        assert_eq!(value.method.as_deref(), Some("keysend"));
        assert_eq!(value.recipients.len(), 1);
        assert_eq!(value.recipients[0].address.as_deref(), Some("abc"));
        assert_eq!(value.recipients[0].split, Some(100));
        assert_eq!(value.recipients[0].custom_key.as_deref(), Some("k"));
        assert_eq!(feed.live_items.len(), 1);
        assert_eq!(feed.live_items[0].guid, "live-1");
        assert_eq!(feed.live_items[0].status.as_deref(), Some("live"));
        assert_eq!(feed.live_items[0].title.as_deref(), Some("Live Stream"));
        assert_eq!(
            feed.live_items[0].content_link.as_deref(),
            Some("https://example.com/live.mp3")
        );
        let episode = &feed.episodes[0];
        assert_eq!(episode.persons.len(), 1);
        assert_eq!(episode.persons[0].name, "Bob");
        assert_eq!(episode.persons[0].role.as_deref(), Some("guest"));
        assert_eq!(episode.soundbites.len(), 1);
        assert!((episode.soundbites[0].start_time - 12.5).abs() < f64::EPSILON);
        assert!((episode.soundbites[0].duration - 30.0).abs() < f64::EPSILON);
        assert_eq!(episode.soundbites[0].title.as_deref(), Some("Intro"));
    }

    #[test]
    fn strip_html_tags_should_remove_markup_and_preserve_line_breaks() {
        assert_eq!(
            strip_html_tags("<p>First<br/>line</p>\n  <a href=\"x\">link</a>"),
            "First\nline\n\nlink"
        );
        assert_eq!(
            strip_html_tags("<p>One &amp; two</p><p>Three</p><ul><li>Item</li></ul>"),
            "One & two\nThree\n• Item"
        );
    }
}
