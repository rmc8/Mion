use std::time::Duration;

use laravel::http::StatusCode;
use laravel::prelude::*;
use reqwest::Client;
use serde::Deserialize;
use serde_json::json;
use url::Url;

use crate::models::User;
use crate::support::api_error::ApiError;

const SEARCH_TIMEOUT: Duration = Duration::from_secs(10);
const ITUNES_SEARCH_URL: &str = "https://itunes.apple.com/search";
const DEFAULT_PAGE_SIZE: usize = 10;
const MAX_PAGE_SIZE: usize = 50;
const MAX_ITUNES_FETCH: usize = 200;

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
