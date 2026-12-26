use std::time::Duration;

use axum::body::Body;
use futures_util::StreamExt;
use laravel::config::Section;
use laravel::http::{StatusCode, header};
use laravel::prelude::*;
use reqwest::header::LOCATION;

use crate::config::mion::Mion;
use crate::models::{Episode, PROCESSING_CUT, Podcast, User};
use crate::services::transcode::{self, AudioQuality, TranscodeError};
use crate::support::api_error::ApiError;
use crate::support::http as support_http;
use crate::support::media_storage::MediaStorage;
use crate::support::ssrf;

use super::range::{ByteRange, RangeParseError, if_range_matches, parse_byte_range};
use super::{active_episode_file, find_accessible_episode, map_storage_error, media_storage};

const PROXY_MAX_REDIRECTS: usize = 5;
const PROXY_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const PROXY_USER_AGENT: &str = "Mion/0.1 (+https://github.com/rmc8/Mion)";

#[laravel::query]
pub struct StreamQuery {
    pub quality: Option<String>,
    pub pos: Option<f64>,
}

pub async fn stream_episode(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Params(id): Params<u64>,
    request: Request,
) -> laravel::Result<Response> {
    stream_episode_for_user(user.id, id, &mion, request).await
}

pub(crate) async fn stream_episode_for_user(
    user_id: u64,
    id: u64,
    mion: &Mion,
    request: Request,
) -> laravel::Result<Response> {
    let Some(episode) = find_accessible_episode(user_id, id).await? else {
        return Ok(ApiError::not_found("Episode not found.").into_response());
    };
    stream_episode_object(&episode, mion, request).await
}

/// Streams an episode without a per-user access check. Callers must verify access or a valid share
/// token before calling this function.
pub(crate) async fn stream_episode_object(
    episode: &Episode,
    mion: &Mion,
    request: Request,
) -> laravel::Result<Response> {
    let query: StreamQuery = request.query().await?;
    let quality = match AudioQuality::parse(query.quality.as_deref().unwrap_or_default()) {
        Some(quality) => quality,
        None => return Ok(ApiError::bad_request("Unknown audio quality.").into_response()),
    };
    let pos = match query.pos {
        Some(value) if !value.is_finite() || value < 0.0 => {
            return Ok(ApiError::bad_request("pos must be a non-negative number of seconds.").into_response());
        }
        Some(value) => Some(value),
        None => None,
    };

    if crate::services::episode_download::is_ytdlp_episode(episode) && active_episode_file(episode.id).await?.is_none()
    {
        return Ok(ApiError::new(
            StatusCode::CONFLICT,
            "YTDLP_MEDIA_REQUIRES_DOWNLOAD",
            "yt-dlp episodes must be downloaded or opened in their original player.",
        )
        .into_response());
    }

    if quality != AudioQuality::Original {
        return serve_transcoded(episode, quality, pos, mion, &request).await;
    }
    if pos.is_some() {
        return Ok(ApiError::bad_request("pos requires a transcode quality.").into_response());
    }

    if let Some(podcast) = Podcast::find(episode.podcast_id).await?
        && podcast.processing_mode == PROCESSING_CUT
        && let Ok(Some(cut)) = crate::services::cut::cached_cut(episode, mion).await
    {
        let is_head = request.method() == laravel::http::Method::HEAD;
        let range_header = request.header("range").map(ToOwned::to_owned);
        let if_range_header = request.header("if-range").map(ToOwned::to_owned);
        return serve_audio_object(ServeObject {
            storage: &cut.storage,
            key: &cut.key,
            file_len: cut.info.size,
            etag: &cut.info.etag,
            content_type: "audio/mpeg",
            is_head,
            range_header: range_header.as_deref(),
            if_range_header: if_range_header.as_deref(),
        })
        .await;
    }

    if let Some(record) = active_episode_file(episode.id).await? {
        let storage = match media_storage(mion) {
            Ok(storage) => storage,
            Err(err) => return Ok(err.into_response()),
        };
        match storage.head(&record.local_path).await {
            Ok(Some(info)) => {
                let content_type = record
                    .mime_type
                    .as_deref()
                    .or(episode.media_type.as_deref())
                    .unwrap_or("audio/mpeg");
                return serve_audio_object(ServeObject {
                    storage: &storage,
                    key: &record.local_path,
                    file_len: info.size,
                    etag: &info.etag,
                    content_type,
                    is_head: request.method() == laravel::http::Method::HEAD,
                    range_header: request.header("range"),
                    if_range_header: request.header("if-range"),
                })
                .await;
            }
            Ok(None) => {}
            Err(err) => return Ok(map_storage_error(err).into_response()),
        }
    }

    proxy_audio(episode, mion, &request).await
}

async fn serve_transcoded(
    episode: &Episode,
    quality: AudioQuality,
    pos: Option<f64>,
    mion: &Mion,
    request: &Request,
) -> laravel::Result<Response> {
    if pos.is_none() && mion.audio_transcode_cache_enabled {
        let cached = match transcode::ensure_cached(episode, quality, mion).await {
            Ok(cached) => cached,
            Err(err) => return Ok(transcode_error_response(err)),
        };
        return serve_audio_object(ServeObject {
            storage: &cached.storage,
            key: &cached.key,
            file_len: cached.info.size,
            etag: &cached.info.etag,
            content_type: "audio/mpeg",
            is_head: request.method() == laravel::http::Method::HEAD,
            range_header: request.header("range"),
            if_range_header: request.header("if-range"),
        })
        .await;
    }

    let stream = match transcode::stream_transcoded(episode, quality, pos, mion).await {
        Ok(stream) => stream,
        Err(err) => return Ok(transcode_error_response(err)),
    };
    let response = http::Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "audio/mpeg")
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from_stream(stream));
    Ok(response
        .map(Response::from_http)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()))
}

fn transcode_error_response(err: TranscodeError) -> Response {
    let message = err.to_string();
    match err {
        TranscodeError::Disabled => {
            ApiError::new(StatusCode::BAD_REQUEST, "TRANSCODE_DISABLED", message).into_response()
        }
        TranscodeError::InvalidQuality(_) => ApiError::bad_request(message).into_response(),
        _ => ApiError::new(StatusCode::BAD_GATEWAY, "TRANSCODE_FAILED", message).into_response(),
    }
}

struct ProxyRequestHeaders {
    range: Option<String>,
    if_range: Option<String>,
    referer: Option<String>,
}

fn proxy_headers(request: &Request, mion: &Mion) -> ProxyRequestHeaders {
    let is_head = request.method() == laravel::http::Method::HEAD;
    let referer = {
        let value = mion.media_proxy_referer.trim();
        if value.is_empty() {
            None
        } else {
            Some(value.to_string())
        }
    };
    ProxyRequestHeaders {
        range: if is_head {
            None
        } else {
            request.header("range").map(ToOwned::to_owned)
        },
        if_range: if is_head {
            None
        } else {
            request.header("if-range").map(ToOwned::to_owned)
        },
        referer,
    }
}

fn apply_proxy_headers(builder: reqwest::RequestBuilder, headers: &ProxyRequestHeaders) -> reqwest::RequestBuilder {
    let mut builder = builder.header(reqwest::header::ACCEPT_ENCODING, "identity");
    if let Some(range) = headers.range.as_deref() {
        builder = builder.header(reqwest::header::RANGE, range);
    }
    if let Some(if_range) = headers.if_range.as_deref() {
        builder = builder.header(reqwest::header::IF_RANGE, if_range);
    }
    if let Some(referer) = headers.referer.as_deref() {
        builder = builder.header(reqwest::header::REFERER, referer);
    }
    builder
}

async fn proxy_audio(episode: &Episode, mion: &Mion, request: &Request) -> laravel::Result<Response> {
    if !mion.media_proxy_enabled {
        return Ok(Redirect::to(&episode.audio_url).into_response());
    }
    let is_head = request.method() == laravel::http::Method::HEAD;
    let allow_private = mion.allow_private_urls;
    let client = match support_http::client_builder(allow_private)
        .connect_timeout(PROXY_CONNECT_TIMEOUT)
        .read_timeout(Duration::from_secs(mion.media_proxy_timeout_seconds.max(1)))
        .user_agent(PROXY_USER_AGENT)
        .build()
    {
        Ok(client) => client,
        Err(err) => {
            return Ok(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "MEDIA_PROXY_FAILED",
                format!("Failed to build media proxy client: {err}"),
            )
            .into_response());
        }
    };

    let mut current_url = match ssrf::validate_outbound_url(&episode.audio_url, allow_private).await {
        Ok(url) => url,
        Err(err) => {
            return Ok(ApiError::new(
                StatusCode::BAD_GATEWAY,
                "MEDIA_PROXY_FAILED",
                format!("Upstream media URL is not allowed: {err}"),
            )
            .into_response());
        }
    };
    let headers = proxy_headers(request, mion);

    for _ in 0..=PROXY_MAX_REDIRECTS {
        let builder = if is_head {
            client.head(current_url.clone())
        } else {
            client.get(current_url.clone())
        };
        let response = match apply_proxy_headers(builder, &headers).send().await {
            Ok(response) => response,
            Err(err) => {
                return Ok(ApiError::new(
                    StatusCode::BAD_GATEWAY,
                    "MEDIA_PROXY_FAILED",
                    format!("Upstream media request failed: {err}"),
                )
                .into_response());
            }
        };
        let status = response.status();
        if status.is_redirection() {
            let Some(location) = response.headers().get(LOCATION).and_then(|value| value.to_str().ok()) else {
                return Ok(ApiError::new(
                    StatusCode::BAD_GATEWAY,
                    "MEDIA_PROXY_FAILED",
                    "Upstream media redirect is missing a Location header.",
                )
                .into_response());
            };
            let next_url = match current_url.join(location) {
                Ok(url) => url,
                Err(err) => {
                    return Ok(ApiError::new(
                        StatusCode::BAD_GATEWAY,
                        "MEDIA_PROXY_FAILED",
                        format!("Invalid upstream redirect: {err}"),
                    )
                    .into_response());
                }
            };
            current_url = match ssrf::validate_outbound_url(next_url.as_str(), allow_private).await {
                Ok(url) => url,
                Err(err) => {
                    return Ok(ApiError::new(
                        StatusCode::BAD_GATEWAY,
                        "MEDIA_PROXY_FAILED",
                        format!("Upstream media redirect is not allowed: {err}"),
                    )
                    .into_response());
                }
            };
            continue;
        }

        let status_code = StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
        if !status.is_success() && status_code != StatusCode::RANGE_NOT_SATISFIABLE {
            return Ok(ApiError::new(
                StatusCode::BAD_GATEWAY,
                "MEDIA_PROXY_FAILED",
                format!("Upstream media returned HTTP {}.", status.as_u16()),
            )
            .into_response());
        }

        let mut builder = http::Response::builder().status(status_code);
        for name in [
            "content-type",
            "content-length",
            "content-range",
            "accept-ranges",
            "etag",
            "last-modified",
            "cache-control",
        ] {
            if let Some(value) = response.headers().get(name).and_then(|value| value.to_str().ok()) {
                builder = builder.header(name, value);
            }
        }
        if response.headers().get("content-type").is_none() {
            let content_type = episode.media_type.as_deref().unwrap_or("audio/mpeg");
            builder = builder.header(header::CONTENT_TYPE, content_type);
        }
        let body = if is_head {
            Body::empty()
        } else {
            let stream = response
                .bytes_stream()
                .map(|chunk| chunk.map_err(|err| std::io::Error::other(err.to_string())));
            Body::from_stream(stream)
        };
        return match builder.body(body).map(Response::from_http) {
            Ok(response) => Ok(response),
            Err(_) => Ok(StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        };
    }

    Ok(ApiError::new(
        StatusCode::BAD_GATEWAY,
        "MEDIA_PROXY_FAILED",
        "Too many upstream media redirects.",
    )
    .into_response())
}

/// Serves a stored media object (with Range/HEAD/If-Range) without an episode access check.
/// Callers must authorize access to the object.
pub(crate) async fn serve_stored_media(
    mion: &Mion,
    key: &str,
    content_type: &str,
    request: &Request,
) -> laravel::Result<Response> {
    let storage = match media_storage(mion) {
        Ok(storage) => storage,
        Err(err) => return Ok(err.into_response()),
    };
    let info = match storage.head(key).await {
        Ok(Some(info)) => info,
        Ok(None) => return Ok(ApiError::not_found("Media not found.").into_response()),
        Err(err) => return Ok(map_storage_error(err).into_response()),
    };
    serve_audio_object(ServeObject {
        storage: &storage,
        key,
        file_len: info.size,
        etag: &info.etag,
        content_type,
        is_head: request.method() == laravel::http::Method::HEAD,
        range_header: request.header("range"),
        if_range_header: request.header("if-range"),
    })
    .await
}

struct ServeObject<'a> {
    storage: &'a MediaStorage,
    key: &'a str,
    file_len: u64,
    etag: &'a str,
    content_type: &'a str,
    is_head: bool,
    range_header: Option<&'a str>,
    if_range_header: Option<&'a str>,
}

async fn serve_audio_object(context: ServeObject<'_>) -> laravel::Result<Response> {
    let ServeObject {
        storage,
        key,
        file_len,
        etag,
        content_type,
        is_head,
        range_header,
        if_range_header,
    } = context;
    // RFC 9110: ignore Range/If-Range on HEAD requests.
    let effective_range = if is_head {
        None
    } else if let Some(if_range) = if_range_header
        && !if_range_matches(if_range, etag)
    {
        None
    } else {
        range_header
    };

    let (status, start, end) = if let Some(raw) = effective_range {
        match parse_byte_range(raw, file_len) {
            Ok(Some(ByteRange::Inclusive { start, end })) => (StatusCode::PARTIAL_CONTENT, start, end),
            Ok(None) => (StatusCode::OK, 0, file_len.saturating_sub(1)),
            Err(RangeParseError) => {
                let response = http::Response::builder()
                    .status(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(header::ACCEPT_RANGES, "bytes")
                    .header(header::CONTENT_RANGE, format!("bytes */{file_len}"))
                    .header(header::ETAG, etag)
                    .body(Body::empty());
                return Ok(response
                    .map(Response::from_http)
                    .unwrap_or_else(|_| StatusCode::RANGE_NOT_SATISFIABLE.into_response()));
            }
        }
    } else {
        (StatusCode::OK, 0, file_len.saturating_sub(1))
    };

    let content_len = if file_len == 0 { 0 } else { end - start + 1 };

    let mut builder = http::Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, content_len.to_string())
        .header(header::ETAG, etag);

    if status == StatusCode::PARTIAL_CONTENT {
        builder = builder.header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{file_len}"));
    }

    if is_head || content_len == 0 {
        let response = builder.body(Body::empty());
        return Ok(response
            .map(Response::from_http)
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()));
    }

    let stream = match storage.stream_range(key, start, end).await {
        Ok(Some(stream)) => stream,
        Ok(None) => return Ok(ApiError::not_found("Episode media not found.").into_response()),
        Err(err) => return Ok(map_storage_error(err).into_response()),
    };
    let response = builder.body(Body::from_stream(stream));
    Ok(response
        .map(Response::from_http)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()))
}
