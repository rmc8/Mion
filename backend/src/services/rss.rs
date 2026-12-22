use std::collections::HashMap;
use std::time::Duration;

use feed_rs::model::{Entry, Feed};
use feed_rs::parser;
use futures_util::StreamExt;
use laravel::time::Timestamp;
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, LOCATION};
use reqwest::{Client, StatusCode, redirect};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

use crate::support::auth::hash_token;
use crate::support::ssrf::{SsrfError, validate_outbound_url};

const FEED_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_REDIRECTS: usize = 5;
const MAX_FEED_BYTES: usize = 10 * 1024 * 1024;
const MAX_DURATION_SECONDS: i64 = 7 * 24 * 3600;
const USER_AGENT: &str = "Mion/0.1 (+https://github.com/mion)";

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

#[derive(Debug, Clone)]
struct ChaptersMeta {
    url: String,
    media_type: Option<String>,
}

#[derive(Debug, Clone)]
struct TranscriptMeta {
    url: String,
    media_type: Option<String>,
    language: Option<String>,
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

/// Fetches and parses a podcast RSS/Atom feed with SSRF protection, redirect validation,
/// body size limits, and conditional GET headers.
///
/// # Errors
///
/// Returns a `FeedError` if URL validation fails, the request fails or exceeds limits,
/// or the XML cannot be parsed.
pub async fn fetch_feed(
    raw_url: &str,
    etag: Option<&str>,
    last_modified: Option<&str>,
    allow_private: bool,
) -> Result<FetchOutcome, FeedError> {
    let client = Client::builder()
        .timeout(FEED_TIMEOUT)
        .redirect(redirect::Policy::none())
        .user_agent(USER_AGENT)
        .build()
        .map_err(FeedError::ClientBuild)?;

    let mut current_url = validate_outbound_url(raw_url, allow_private).await?;
    let mut moved_to_url: Option<String> = None;

    for _ in 0..=MAX_REDIRECTS {
        let mut request = client.get(current_url.clone());
        if let Some(value) = etag {
            request = request.header(IF_NONE_MATCH, value);
        }
        if let Some(value) = last_modified {
            request = request.header(IF_MODIFIED_SINCE, value);
        }

        let response = request.send().await.map_err(FeedError::Request)?;
        let status = response.status();

        if status == StatusCode::NOT_MODIFIED {
            return Ok(FetchOutcome::NotModified);
        }

        if status.is_redirection() {
            let location = response
                .headers()
                .get(LOCATION)
                .and_then(|val| val.to_str().ok())
                .ok_or(FeedError::MissingRedirectLocation)?;
            let next_url = current_url
                .join(location)
                .map_err(|err| SsrfError::InvalidUrl(err.to_string()))?;
            let validated = validate_outbound_url(next_url.as_str(), allow_private).await?;

            if matches!(status, StatusCode::MOVED_PERMANENTLY | StatusCode::PERMANENT_REDIRECT) {
                moved_to_url = Some(validated.to_string());
            }

            current_url = validated;
            continue;
        }

        if !status.is_success() {
            return Err(FeedError::HttpStatus(status.as_u16()));
        }

        let new_etag = response
            .headers()
            .get(ETAG)
            .and_then(|val| val.to_str().ok())
            .map(ToOwned::to_owned);
        let new_last_modified = response
            .headers()
            .get(LAST_MODIFIED)
            .and_then(|val| val.to_str().ok())
            .map(ToOwned::to_owned);

        let body = read_limited_body(response).await?;
        let feed = parse_feed_bytes(&body)?;

        return Ok(FetchOutcome::Fetched {
            feed: Box::new(feed),
            final_url: current_url.to_string(),
            moved_to_url,
            etag: new_etag,
            last_modified: new_last_modified,
        });
    }

    Err(FeedError::TooManyRedirects)
}

async fn read_limited_body(response: reqwest::Response) -> Result<Vec<u8>, FeedError> {
    if let Some(len) = response.content_length()
        && usize::try_from(len).is_ok_and(|size| size > MAX_FEED_BYTES)
    {
        return Err(FeedError::ResponseTooLarge);
    }

    let mut buffer = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(FeedError::Request)?;
        if buffer.len().saturating_add(bytes.len()) > MAX_FEED_BYTES {
            return Err(FeedError::ResponseTooLarge);
        }
        buffer.extend_from_slice(&bytes);
    }

    Ok(buffer)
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

#[derive(Default)]
struct Podcast2Meta {
    persons: Vec<Person>,
    funding: Vec<Funding>,
    value: Option<ValueInfo>,
    live_items: Vec<LiveItem>,
    entry_persons: HashMap<String, Vec<Person>>,
    entry_soundbites: HashMap<String, Vec<Soundbite>>,
}

fn extract_podcast2_meta(bytes: &[u8]) -> Podcast2Meta {
    use quick_xml::Reader;
    use quick_xml::events::{BytesStart, Event};

    fn attrs(e: &BytesStart<'_>, decoder: quick_xml::Decoder) -> HashMap<String, String> {
        let mut map = HashMap::new();
        for attr in e.attributes().flatten() {
            let Ok(value) = attr.decode_and_unescape_value(decoder) else {
                continue;
            };
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            let key = String::from_utf8_lossy(attr.key.local_name().as_ref()).into_owned();
            map.insert(key, value.to_string());
        }
        map
    }

    fn attr_num(map: &HashMap<String, String>, keys: &[&str]) -> Option<f64> {
        keys.iter()
            .find_map(|key| map.get(*key).and_then(|value| value.parse::<f64>().ok()))
    }

    fn person_from(map: &HashMap<String, String>) -> Person {
        Person {
            name: map.get("name").cloned().unwrap_or_default(),
            role: map.get("role").cloned(),
            group: map.get("group").cloned(),
            img: map.get("img").cloned(),
            href: map.get("href").cloned(),
        }
    }

    fn soundbite_from(map: &HashMap<String, String>) -> Soundbite {
        Soundbite {
            start_time: attr_num(map, &["startTime", "start-time", "start_time", "start"]).unwrap_or(-1.0),
            duration: attr_num(map, &["duration"]).unwrap_or(0.0),
            title: map.get("title").cloned(),
        }
    }

    fn recipient_from(map: &HashMap<String, String>) -> ValueRecipient {
        ValueRecipient {
            name: map.get("name").cloned(),
            recipient_type: map.get("type").cloned(),
            address: map.get("address").cloned(),
            split: map.get("split").and_then(|value| value.parse::<i64>().ok()),
            custom_key: map.get("customKey").or_else(|| map.get("custom-key")).cloned(),
            custom_value: map.get("customValue").or_else(|| map.get("custom-value")).cloned(),
        }
    }

    fn value_from(map: &HashMap<String, String>) -> ValueInfo {
        ValueInfo {
            value_type: map.get("type").cloned(),
            method: map.get("method").cloned(),
            suggested: map.get("suggested").cloned(),
            recipients: Vec::new(),
        }
    }

    let mut reader = Reader::from_reader(bytes);
    let mut buf = Vec::new();
    let mut meta = Podcast2Meta::default();

    let mut in_item = false;
    let mut in_live = false;
    let mut in_value = false;
    let mut capture_guid = false;
    let mut guid_buf = String::new();
    let mut item_persons: Vec<Person> = Vec::new();
    let mut item_soundbites: Vec<Soundbite> = Vec::new();
    let mut pending_person: Option<Person> = None;
    let mut person_text = String::new();
    let mut pending_soundbite: Option<Soundbite> = None;
    let mut soundbite_text = String::new();
    let mut pending_funding: Option<Funding> = None;
    let mut funding_text = String::new();
    let mut live_builder: Option<LiveItem> = None;
    let mut live_field: Option<&'static str> = None;
    let mut live_text = String::new();
    let mut value_builder: Option<ValueInfo> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) | Err(_) => break,
            Ok(Event::Start(e)) => {
                let local = e.local_name();
                let name = local.as_ref();
                let map = attrs(&e, reader.decoder());
                match name {
                    b"item" if !in_live => {
                        in_item = true;
                        guid_buf.clear();
                        item_persons.clear();
                        item_soundbites.clear();
                    }
                    b"liveItem" => {
                        in_live = true;
                        live_field = None;
                        live_builder = Some(LiveItem {
                            status: map.get("status").cloned(),
                            start: map.get("start").cloned(),
                            end: map.get("end").cloned(),
                            content_link: map.get("url").cloned().or_else(|| map.get("href").cloned()),
                            ..LiveItem::default()
                        });
                    }
                    b"guid" if in_live => {
                        live_field = Some("guid");
                        live_text.clear();
                    }
                    b"title" if in_live => {
                        live_field = Some("title");
                        live_text.clear();
                    }
                    b"description" if in_live => {
                        live_field = Some("description");
                        live_text.clear();
                    }
                    b"link" if in_live => {
                        live_field = Some("link");
                        live_text.clear();
                    }
                    b"enclosure" | b"content" if in_live => {
                        if let Some(live) = live_builder.as_mut()
                            && live.content_link.is_none()
                        {
                            live.content_link = map.get("url").cloned().or_else(|| map.get("href").cloned());
                        }
                    }
                    b"image" if in_live => {
                        if let Some(live) = live_builder.as_mut()
                            && live.image.is_none()
                        {
                            live.image = map.get("href").cloned().or_else(|| map.get("url").cloned());
                        }
                    }
                    b"person" if !in_live => {
                        pending_person = Some(person_from(&map));
                        person_text.clear();
                    }
                    b"funding" if !in_item && !in_live && !in_value => {
                        if let Some(url) = map.get("url").cloned() {
                            pending_funding = Some(Funding {
                                url,
                                message: map.get("message").cloned(),
                            });
                            funding_text.clear();
                        }
                    }
                    b"value" if !in_item && !in_live => {
                        in_value = true;
                        value_builder = Some(value_from(&map));
                    }
                    b"valueRecipient" if in_value => {
                        if let Some(value) = value_builder.as_mut() {
                            value.recipients.push(recipient_from(&map));
                        }
                    }
                    b"soundbite" if in_item && !in_live => {
                        pending_soundbite = Some(soundbite_from(&map));
                        soundbite_text.clear();
                    }
                    b"guid" if in_item && !in_live => {
                        capture_guid = true;
                        guid_buf.clear();
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                let local = e.local_name();
                let name = local.as_ref();
                let map = attrs(&e, reader.decoder());
                match name {
                    b"liveItem" => {
                        let live = LiveItem {
                            status: map.get("status").cloned(),
                            start: map.get("start").cloned(),
                            end: map.get("end").cloned(),
                            content_link: map.get("url").cloned().or_else(|| map.get("href").cloned()),
                            ..LiveItem::default()
                        };
                        if !live.guid.is_empty() || live.title.is_some() || live.status.is_some() {
                            meta.live_items.push(live);
                        }
                    }
                    b"person" if !in_live => {
                        let person = person_from(&map);
                        if !person.name.is_empty() {
                            if in_item {
                                item_persons.push(person);
                            } else {
                                meta.persons.push(person);
                            }
                        }
                    }
                    b"funding" if !in_item && !in_live && !in_value => {
                        if let Some(url) = map.get("url").cloned() {
                            meta.funding.push(Funding {
                                url,
                                message: map.get("message").cloned(),
                            });
                        }
                    }
                    b"value" if !in_item && !in_live => {
                        let value = value_from(&map);
                        meta.value = Some(value);
                    }
                    b"valueRecipient" if in_value => {
                        if let Some(value) = value_builder.as_mut() {
                            value.recipients.push(recipient_from(&map));
                        }
                    }
                    b"soundbite" if in_item && !in_live => {
                        let mut bite = soundbite_from(&map);
                        if bite.title.is_none() {
                            bite.title = map.get("title").cloned();
                        }
                        if bite.start_time >= 0.0 {
                            item_soundbites.push(bite);
                        }
                    }
                    b"enclosure" | b"content" if in_live => {
                        if let Some(live) = live_builder.as_mut()
                            && live.content_link.is_none()
                        {
                            live.content_link = map.get("url").cloned().or_else(|| map.get("href").cloned());
                        }
                    }
                    b"image" if in_live => {
                        if let Some(live) = live_builder.as_mut()
                            && live.image.is_none()
                        {
                            live.image = map.get("href").cloned().or_else(|| map.get("url").cloned());
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(e)) => {
                let Ok(text) = e.unescape() else {
                    buf.clear();
                    continue;
                };
                let text = text.into_owned();
                if capture_guid {
                    guid_buf.push_str(&text);
                }
                if pending_person.is_some() {
                    person_text.push_str(&text);
                }
                if pending_soundbite.is_some() {
                    soundbite_text.push_str(&text);
                }
                if pending_funding.is_some() {
                    funding_text.push_str(&text);
                }
                if live_field.is_some() {
                    live_text.push_str(&text);
                }
            }
            Ok(Event::CData(e)) => {
                let text = String::from_utf8_lossy(&e.into_inner()).into_owned();
                if capture_guid {
                    guid_buf.push_str(&text);
                }
                if pending_person.is_some() {
                    person_text.push_str(&text);
                }
                if pending_soundbite.is_some() {
                    soundbite_text.push_str(&text);
                }
                if pending_funding.is_some() {
                    funding_text.push_str(&text);
                }
                if live_field.is_some() {
                    live_text.push_str(&text);
                }
            }
            Ok(Event::End(e)) => {
                let local = e.local_name();
                match local.as_ref() {
                    b"item" if in_item && !in_live => {
                        in_item = false;
                        capture_guid = false;
                        let key = guid_buf.trim().to_string();
                        if !key.is_empty() {
                            if !item_persons.is_empty() {
                                meta.entry_persons
                                    .insert(key.clone(), std::mem::take(&mut item_persons));
                            }
                            if !item_soundbites.is_empty() {
                                meta.entry_soundbites.insert(key, std::mem::take(&mut item_soundbites));
                            }
                        }
                        item_persons.clear();
                        item_soundbites.clear();
                    }
                    b"liveItem" if in_live => {
                        in_live = false;
                        live_field = None;
                        live_text.clear();
                        if let Some(live) = live_builder.take()
                            && (!live.guid.trim().is_empty() || live.title.is_some() || live.status.is_some())
                        {
                            meta.live_items.push(live);
                        }
                    }
                    b"guid" | b"id" if in_item && !in_live => {
                        capture_guid = false;
                    }
                    b"guid" | b"title" | b"description" | b"link" if in_live => {
                        if let Some(live) = live_builder.as_mut() {
                            let value = live_text.trim().to_string();
                            match live_field {
                                Some("guid") => live.guid = value,
                                Some("title") => live.title = Some(value).filter(|v| !v.is_empty()),
                                Some("description") => {
                                    live.description = Some(value).filter(|v| !v.is_empty());
                                }
                                Some("link") if live.content_link.is_none() && !value.is_empty() => {
                                    live.content_link = Some(value);
                                }
                                _ => {}
                            }
                        }
                        live_field = None;
                        live_text.clear();
                    }
                    b"person" => {
                        if let Some(mut person) = pending_person.take() {
                            let text = person_text.trim();
                            if person.name.is_empty() {
                                person.name = text.to_string();
                            }
                            if !person.name.is_empty() {
                                if in_item && !in_live {
                                    item_persons.push(person);
                                } else if !in_live {
                                    meta.persons.push(person);
                                }
                            }
                        }
                        person_text.clear();
                    }
                    b"soundbite" if in_item && !in_live => {
                        if let Some(mut bite) = pending_soundbite.take() {
                            let text = soundbite_text.trim();
                            if bite.title.is_none() && !text.is_empty() {
                                bite.title = Some(text.to_string());
                            }
                            if bite.start_time >= 0.0 {
                                item_soundbites.push(bite);
                            }
                        }
                        soundbite_text.clear();
                    }
                    b"funding" => {
                        if let Some(mut funding) = pending_funding.take() {
                            let text = funding_text.trim();
                            if funding.message.is_none() && !text.is_empty() {
                                funding.message = Some(text.to_string());
                            }
                            meta.funding.push(funding);
                        }
                        funding_text.clear();
                    }
                    b"value" if in_value => {
                        in_value = false;
                        if let Some(value) = value_builder.take() {
                            meta.value = Some(value);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        buf.clear();
    }

    meta
}

/// Extracts Podcasting 2.0 `<podcast:chapters>` elements keyed by item guid/id.
fn extract_chapters_map(bytes: &[u8]) -> HashMap<String, ChaptersMeta> {
    use quick_xml::Reader;
    use quick_xml::events::Event;

    let mut reader = Reader::from_reader(bytes);
    let mut buf = Vec::new();
    let mut map = HashMap::new();
    let mut in_item = false;
    let mut guid: Option<String> = None;
    let mut capture_guid = false;
    let mut candidate: Option<ChaptersMeta> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) | Err(_) => break,
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"item" | b"entry" => {
                    in_item = true;
                    guid = None;
                    candidate = None;
                }
                b"guid" | b"id" if in_item => capture_guid = true,
                b"chapters" if in_item => candidate = chapters_meta(&e, reader.decoder()),
                _ => {}
            },
            Ok(Event::Empty(e)) => {
                if in_item
                    && e.local_name().as_ref() == b"chapters"
                    && let Some(meta) = chapters_meta(&e, reader.decoder())
                {
                    candidate = Some(meta);
                }
            }
            Ok(Event::Text(e)) if capture_guid => {
                if let Ok(text) = e.unescape() {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        guid.get_or_insert_with(String::new).push_str(trimmed);
                    }
                }
            }
            Ok(Event::CData(e)) if capture_guid => {
                let raw = e.into_inner();
                let text = String::from_utf8_lossy(&raw);
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    guid.get_or_insert_with(String::new).push_str(trimmed);
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"guid" | b"id" => capture_guid = false,
                b"item" | b"entry" => {
                    in_item = false;
                    capture_guid = false;
                    if let Some(key) = guid.take()
                        && !key.trim().is_empty()
                        && let Some(meta) = candidate.take()
                    {
                        map.insert(key.trim().to_string(), meta);
                    }
                    candidate = None;
                }
                _ => {}
            },
            _ => {}
        }
        buf.clear();
    }
    map
}

fn chapters_meta(e: &quick_xml::events::BytesStart<'_>, decoder: quick_xml::Decoder) -> Option<ChaptersMeta> {
    let mut url = None;
    let mut media_type = None;
    for attr in e.attributes().flatten() {
        let Ok(value) = attr.decode_and_unescape_value(decoder) else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match attr.key.local_name().as_ref() {
            b"url" => url = Some(value.to_string()),
            b"type" => media_type = Some(value.to_string()),
            _ => {}
        }
    }
    let url = url?;
    if Url::parse(&url).is_err() {
        return None;
    }
    Some(ChaptersMeta { url, media_type })
}

/// Extracts Podcasting 2.0 `<podcast:transcript>` elements keyed by the item's `<guid>`/`<id>`.
///
/// `feed-rs` does not expose the podcast namespace, so this runs a lightweight XML pass over the
/// same bytes. Items without a guid are skipped because they cannot be matched reliably.
fn extract_transcript_map(bytes: &[u8]) -> HashMap<String, TranscriptMeta> {
    use quick_xml::Reader;
    use quick_xml::events::Event;

    let mut reader = Reader::from_reader(bytes);
    let mut buf = Vec::new();
    let mut map = HashMap::new();

    let mut in_item = false;
    let mut guid: Option<String> = None;
    let mut capture_guid = false;
    let mut candidates: Vec<TranscriptMeta> = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) | Err(_) => break,
            Ok(Event::Start(e)) => {
                let name = e.local_name();
                match name.as_ref() {
                    b"item" | b"entry" => {
                        in_item = true;
                        guid = None;
                        candidates.clear();
                    }
                    b"guid" | b"id" if in_item => capture_guid = true,
                    b"transcript" if in_item => {
                        if let Some(meta) = transcript_meta(&e, reader.decoder()) {
                            candidates.push(meta);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                if in_item
                    && e.local_name().as_ref() == b"transcript"
                    && let Some(meta) = transcript_meta(&e, reader.decoder())
                {
                    candidates.push(meta);
                }
            }
            Ok(Event::Text(e)) if capture_guid => {
                if let Ok(text) = e.unescape() {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        guid.get_or_insert_with(String::new).push_str(trimmed);
                    }
                }
            }
            Ok(Event::CData(e)) if capture_guid => {
                let raw = e.into_inner();
                let text = String::from_utf8_lossy(&raw);
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    guid.get_or_insert_with(String::new).push_str(trimmed);
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"guid" | b"id" => capture_guid = false,
                b"item" | b"entry" => {
                    in_item = false;
                    capture_guid = false;
                    if let Some(key) = guid.take() {
                        let key = key.trim().to_string();
                        if !key.is_empty()
                            && let Some(meta) = pick_transcript(std::mem::take(&mut candidates))
                        {
                            map.insert(key, meta);
                        }
                    }
                    candidates.clear();
                }
                _ => {}
            },
            _ => {}
        }
        buf.clear();
    }

    map
}

fn transcript_meta(e: &quick_xml::events::BytesStart<'_>, decoder: quick_xml::Decoder) -> Option<TranscriptMeta> {
    let mut url = None;
    let mut media_type = None;
    let mut language = None;
    for attr in e.attributes().flatten() {
        let Ok(value) = attr.decode_and_unescape_value(decoder) else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match attr.key.local_name().as_ref() {
            b"url" => url = Some(value.to_string()),
            b"type" => media_type = Some(value.to_string()),
            b"language" => language = Some(value.to_string()),
            _ => {}
        }
    }
    let url = url?;
    if Url::parse(&url).is_err() {
        return None;
    }
    Some(TranscriptMeta {
        url,
        media_type,
        language,
    })
}

fn pick_transcript(candidates: Vec<TranscriptMeta>) -> Option<TranscriptMeta> {
    let score = |meta: &TranscriptMeta| -> u8 {
        let raw = meta.media_type.clone().unwrap_or_default().to_ascii_lowercase();
        let hint = raw.split(';').next().unwrap_or("").trim();
        match hint {
            "application/json" => 0,
            "text/vtt" => 1,
            "application/x-subrip" | "application/srt" | "text/srt" => 2,
            "text/plain" => 3,
            "" => 4,
            _ => 8,
        }
    };
    candidates.into_iter().min_by_key(|meta| score(meta))
}

fn normalize_feed(feed: Feed) -> ParsedFeed {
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
