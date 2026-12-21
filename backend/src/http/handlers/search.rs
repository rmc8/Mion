use std::collections::HashMap;
use std::time::Duration;

use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use reqwest::Client;
use serde::Deserialize;
use serde_json::json;
use url::Url;

use crate::config::mion::Mion;
use crate::models::User;
use crate::services::podcast_index;
use crate::services::rss::{self, FetchOutcome};
use crate::support::api_error::ApiError;

const SEARCH_TIMEOUT: Duration = Duration::from_secs(10);
const ITUNES_SEARCH_URL: &str = "https://itunes.apple.com/search";
const ITUNES_LOOKUP_URL: &str = "https://itunes.apple.com/lookup";
const ITUNES_RSS_BASE_URL: &str = "https://itunes.apple.com";
const DEFAULT_PAGE_SIZE: usize = 10;
const MAX_PAGE_SIZE: usize = 50;
const MAX_ITUNES_FETCH: usize = 200;
const DEFAULT_CHART_LIMIT: usize = 20;
const MAX_CHART_LIMIT: usize = 100;

#[laravel::query]
pub struct TopChartsQuery {
    pub country: Option<String>,
    pub genre: Option<u32>,
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct ItunesRssEnvelope {
    feed: ItunesRssFeed,
}

#[derive(Debug, Deserialize)]
struct ItunesRssFeed {
    #[serde(default)]
    entry: Vec<ItunesRssEntry>,
}

#[derive(Debug, Deserialize)]
struct ItunesRssEntry {
    id: ItunesRssId,
    #[serde(rename = "im:name")]
    name: ItunesRssLabel,
    #[serde(rename = "im:artist")]
    artist: Option<ItunesRssLabel>,
    #[serde(rename = "im:image", default)]
    images: Vec<ItunesRssLabel>,
    category: Option<ItunesRssCategory>,
    link: Option<ItunesRssLink>,
}

#[derive(Debug, Deserialize)]
struct ItunesRssId {
    attributes: ItunesRssIdAttrs,
}

#[derive(Debug, Deserialize)]
struct ItunesRssIdAttrs {
    #[serde(rename = "im:id")]
    im_id: String,
}

#[derive(Debug, Deserialize)]
struct ItunesRssLabel {
    label: String,
}

#[derive(Debug, Deserialize)]
struct ItunesRssCategory {
    attributes: ItunesRssCategoryAttrs,
}

#[derive(Debug, Deserialize)]
struct ItunesRssCategoryAttrs {
    label: String,
}

#[derive(Debug, Deserialize)]
struct ItunesRssLink {
    attributes: ItunesRssLinkAttrs,
}

#[derive(Debug, Deserialize)]
struct ItunesRssLinkAttrs {
    href: String,
}

#[laravel::query]
pub struct PodcastIndexQuery {
    pub q: Option<String>,
    pub limit: Option<u64>,
}

pub async fn podcastindex_config(mion: Section<Mion>) -> Response {
    Json(json!({ "enabled": podcast_index::is_configured(&mion) })).into_response()
}

pub async fn podcastindex_search(
    Authenticated(_user): Authenticated<User>,
    mion: Section<Mion>,
    Query(query): Query<PodcastIndexQuery>,
) -> laravel::Result<Response> {
    let Some(term) = query.q.as_deref().map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(ApiError::bad_request("Query parameter 'q' must not be empty.").into_response());
    };
    if !podcast_index::is_configured(&mion) {
        return Ok(ApiError::new(
            StatusCode::BAD_REQUEST,
            "PODCASTINDEX_NOT_CONFIGURED",
            "Podcast Index API keys are not configured.",
        )
        .into_response());
    }
    match podcast_index::search(&mion, term, query.limit.unwrap_or(20)).await {
        Ok(results) => Ok(Json(results).into_response()),
        Err(message) => Ok(ApiError::new(StatusCode::BAD_GATEWAY, "PODCASTINDEX_FAILED", message).into_response()),
    }
}

#[laravel::query]
pub struct SearchQuery {
    pub q: String,
    pub country: Option<String>,
    pub lang: Option<String>,
    pub page: Option<usize>,
    pub page_size: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct ItunesResponse {
    results: Vec<ItunesPodcast>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItunesPodcast {
    collection_id: Option<i64>,
    collection_name: Option<String>,
    artist_name: Option<String>,
    feed_url: Option<String>,
    artwork_url600: Option<String>,
    artwork_url100: Option<String>,
    primary_genre_name: Option<String>,
    country: Option<String>,
    track_count: Option<i64>,
}

pub async fn index(Authenticated(_user): Authenticated<User>, Query(query): Query<SearchQuery>) -> Response {
    let term = query.q.trim();
    if term.is_empty() {
        return ApiError::bad_request("Query parameter 'q' must not be empty.").into_response();
    }

    let country = query
        .country
        .as_deref()
        .map(str::trim)
        .filter(|value| value.len() == 2 && value.bytes().all(|b| b.is_ascii_alphabetic()))
        .map(str::to_ascii_uppercase)
        .unwrap_or_else(|| "JP".to_string());

    let lang = query
        .lang
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.len() <= 16)
        .unwrap_or("ja_jp");

    let page_size = query.page_size.unwrap_or(DEFAULT_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE);
    let page = query.page.unwrap_or(1).max(1);
    let offset = page.saturating_sub(1).saturating_mul(page_size);
    // Request one extra item so we can tell accurately whether another page exists.
    let fetch_limit = offset.saturating_add(page_size).saturating_add(1).min(MAX_ITUNES_FETCH);

    let Ok(mut url) = Url::parse(ITUNES_SEARCH_URL) else {
        return ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL_ERROR",
            "Invalid search endpoint URL.",
        )
        .into_response();
    };

    url.query_pairs_mut()
        .append_pair("media", "podcast")
        .append_pair("entity", "podcast")
        .append_pair("term", term)
        .append_pair("country", &country)
        .append_pair("lang", lang)
        .append_pair("limit", &fetch_limit.to_string());

    let Ok(client) = Client::builder()
        .timeout(SEARCH_TIMEOUT)
        .user_agent("Mion/0.1 (+https://github.com/mion)")
        .build()
    else {
        return ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL_ERROR",
            "Failed to build HTTP client.",
        )
        .into_response();
    };

    let response = match client.get(url).send().await {
        Ok(res) if res.status().is_success() => res,
        Ok(res) => {
            return ApiError::new(
                StatusCode::BAD_GATEWAY,
                "SEARCH_FAILED",
                format!("Search directory returned HTTP {}.", res.status().as_u16()),
            )
            .into_response();
        }
        Err(err) => {
            return ApiError::new(
                StatusCode::BAD_GATEWAY,
                "SEARCH_FAILED",
                format!("Failed to reach podcast directory: {err}"),
            )
            .into_response();
        }
    };

    let Ok(bytes) = response.bytes().await else {
        return ApiError::new(
            StatusCode::BAD_GATEWAY,
            "SEARCH_FAILED",
            "Failed to read podcast directory response.",
        )
        .into_response();
    };

    let parsed: ItunesResponse = match serde_json::from_slice(&bytes) {
        Ok(data) => data,
        Err(err) => {
            return ApiError::new(
                StatusCode::BAD_GATEWAY,
                "SEARCH_FAILED",
                format!("Failed to parse podcast directory response: {err}"),
            )
            .into_response();
        }
    };

    let all_items: Vec<serde_json::Value> = parsed
        .results
        .into_iter()
        .filter_map(|item| {
            let feed_url = item.feed_url?.trim().to_string();
            if feed_url.is_empty() {
                return None;
            }
            Some(json!({
                "id": item.collection_id,
                "title": item.collection_name.unwrap_or_else(|| "Untitled".to_string()),
                "author": item.artist_name,
                "rss_url": feed_url,
                "image_url": item.artwork_url600.or(item.artwork_url100),
                "genre": item.primary_genre_name,
                "country": item.country,
                "episode_count": item.track_count,
            }))
        })
        .collect();

    let total_fetched = all_items.len();
    let has_more = total_fetched > offset.saturating_add(page_size);
    let results: Vec<serde_json::Value> = all_items.into_iter().skip(offset).take(page_size).collect();

    Json(json!({
        "results": results,
        "page": page,
        "page_size": page_size,
        "has_more": has_more,
    }))
    .into_response()
}

#[laravel::query]
pub struct PreviewQuery {
    pub rss_url: String,
}

const PREVIEW_EPISODE_LIMIT: usize = 15;

pub async fn preview(
    Authenticated(_user): Authenticated<User>,
    mion: Section<Mion>,
    Query(query): Query<PreviewQuery>,
) -> Response {
    let rss_url = query.rss_url.trim();
    if rss_url.is_empty() {
        return ApiError::bad_request("Query parameter 'rss_url' must not be empty.").into_response();
    }
    let resolved_url = match crate::services::youtube::resolve_feed_url(rss_url, mion.allow_private_urls).await {
        Ok(url) => url,
        Err(message) => return ApiError::bad_request(message).into_response(),
    };
    let rss_url = resolved_url.as_str();

    match rss::fetch_feed(rss_url, None, None, mion.allow_private_urls).await {
        Ok(FetchOutcome::Fetched { feed, final_url, .. }) => {
            let episodes: Vec<serde_json::Value> = feed
                .episodes
                .iter()
                .take(PREVIEW_EPISODE_LIMIT)
                .map(|ep| {
                    json!({
                        "title": ep.title,
                        "duration_seconds": ep.duration_seconds,
                        "published_at": ep.published_at,
                    })
                })
                .collect();

            Json(json!({
                "rss_url": final_url,
                "title": feed.title,
                "author": feed.author,
                "description_plain": feed.description_plain,
                "categories": feed.categories,
                "image_url": feed.image_url,
                "website_url": feed.website_url,
                "episode_count": feed.episodes.len(),
                "episodes": episodes,
            }))
            .into_response()
        }
        Ok(FetchOutcome::NotModified) => {
            ApiError::bad_request("Feed unexpectedly returned 304 Not Modified.").into_response()
        }
        Err(err) => ApiError::new(
            StatusCode::BAD_GATEWAY,
            "FEED_FETCH_FAILED",
            format!("Failed to load podcast preview: {err}"),
        )
        .into_response(),
    }
}

pub async fn top(Authenticated(_user): Authenticated<User>, Query(query): Query<TopChartsQuery>) -> Response {
    let country = query
        .country
        .as_deref()
        .map(str::trim)
        .filter(|value| value.len() == 2 && value.bytes().all(|b| b.is_ascii_alphabetic()))
        .map(str::to_ascii_uppercase)
        .unwrap_or_else(|| "JP".to_string());
    let country_lower = country.to_ascii_lowercase();
    let limit = query.limit.unwrap_or(DEFAULT_CHART_LIMIT).clamp(1, MAX_CHART_LIMIT);

    let Ok(client) = Client::builder()
        .timeout(SEARCH_TIMEOUT)
        .user_agent("Mion/0.1 (+https://github.com/rmc8/Mion)")
        .build()
    else {
        return ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL_ERROR",
            "Failed to build HTTP client.",
        )
        .into_response();
    };

    let chart_url = match query.genre {
        Some(genre_id) => {
            format!("{ITUNES_RSS_BASE_URL}/{country_lower}/rss/toppodcasts/limit={limit}/genre={genre_id}/json")
        }
        None => format!("{ITUNES_RSS_BASE_URL}/{country_lower}/rss/toppodcasts/limit={limit}/json"),
    };
    let chart_res = match client.get(&chart_url).send().await {
        Ok(res) if res.status().is_success() => res,
        Ok(res) => {
            return ApiError::new(
                StatusCode::BAD_GATEWAY,
                "CHARTS_FAILED",
                format!("Apple Podcasts charts returned HTTP {}.", res.status().as_u16()),
            )
            .into_response();
        }
        Err(err) => {
            return ApiError::new(
                StatusCode::BAD_GATEWAY,
                "CHARTS_FAILED",
                format!("Failed to reach Apple Podcasts charts: {err}"),
            )
            .into_response();
        }
    };

    let Ok(chart_bytes) = chart_res.bytes().await else {
        return ApiError::new(
            StatusCode::BAD_GATEWAY,
            "CHARTS_FAILED",
            "Failed to read Apple Podcasts charts response.",
        )
        .into_response();
    };

    let parsed: ItunesRssEnvelope = match serde_json::from_slice(&chart_bytes) {
        Ok(data) => data,
        Err(err) => {
            return ApiError::new(
                StatusCode::BAD_GATEWAY,
                "CHARTS_FAILED",
                format!("Failed to parse Apple Podcasts charts response: {err}"),
            )
            .into_response();
        }
    };

    // Batch-resolve RSS feed URLs and high-res artwork via a single iTunes lookup call.
    let ids: Vec<&str> = parsed
        .feed
        .entry
        .iter()
        .map(|item| item.id.attributes.im_id.as_str())
        .collect();
    let mut lookup_map: HashMap<String, ItunesPodcast> = HashMap::new();
    if !ids.is_empty()
        && let Ok(mut lookup_url) = Url::parse(ITUNES_LOOKUP_URL)
    {
        lookup_url
            .query_pairs_mut()
            .append_pair("id", &ids.join(","))
            .append_pair("country", &country);
        if let Ok(res) = client.get(lookup_url).send().await
            && res.status().is_success()
            && let Ok(bytes) = res.bytes().await
            && let Ok(data) = serde_json::from_slice::<ItunesResponse>(&bytes)
        {
            for item in data.results {
                if let Some(id) = item.collection_id {
                    lookup_map.insert(id.to_string(), item);
                }
            }
        }
    }

    let results: Vec<serde_json::Value> = parsed
        .feed
        .entry
        .into_iter()
        .enumerate()
        .map(|(index, item)| {
            let item_id = item.id.attributes.im_id;
            let lookup = lookup_map.get(&item_id);
            let rss_url = lookup
                .and_then(|l| l.feed_url.as_deref())
                .map(str::trim)
                .filter(|url| !url.is_empty());
            let image_url = lookup
                .and_then(|l| l.artwork_url600.as_deref().or(l.artwork_url100.as_deref()))
                .or_else(|| item.images.last().map(|img| img.label.as_str()));
            let genre = lookup
                .and_then(|l| l.primary_genre_name.as_deref())
                .or_else(|| item.category.as_ref().map(|c| c.attributes.label.as_str()));

            json!({
                "rank": index + 1,
                "id": item_id,
                "title": item.name.label,
                "author": item.artist.map(|a| a.label),
                "rss_url": rss_url,
                "image_url": image_url,
                "genre": genre,
                "episode_count": lookup.and_then(|l| l.track_count),
                "apple_url": item.link.map(|l| l.attributes.href),
            })
        })
        .collect();

    Json(json!({
        "country": country,
        "genre": query.genre,
        "results": results,
    }))
    .into_response()
}
