use axum::body::Body;
use laravel::config::Section;
use laravel::http::{StatusCode, header};
use laravel::prelude::*;

use crate::config::mion::Mion;
use crate::models::{Episode, User};
use crate::support::api_error::ApiError;
use crate::support::media_storage::MediaStorage;

use super::range::{ByteRange, RangeParseError, if_range_matches, parse_byte_range};
use super::{active_episode_file, find_accessible_episode, map_storage_error, media_storage};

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
    let Some(record) = active_episode_file(episode.id).await? else {
        return Ok(Redirect::to(&episode.audio_url).into_response());
    };

    let storage = match media_storage(mion) {
        Ok(storage) => storage,
        Err(err) => return Ok(err.into_response()),
    };
    let Some(info) = (match storage.head(&record.local_path).await {
        Ok(info) => info,
        Err(err) => return Ok(map_storage_error(err).into_response()),
    }) else {
        return Ok(Redirect::to(&episode.audio_url).into_response());
    };

    let is_head = request.method() == laravel::http::Method::HEAD;
    let range_header = request.header("range").map(ToOwned::to_owned);
    let if_range_header = request.header("if-range").map(ToOwned::to_owned);
    let content_type = record
        .mime_type
        .as_deref()
        .or(episode.media_type.as_deref())
        .unwrap_or("audio/mpeg");

    serve_audio_object(ServeObject {
        storage: &storage,
        key: &record.local_path,
        file_len: info.size,
        etag: &info.etag,
        content_type,
        is_head,
        range_header: range_header.as_deref(),
        if_range_header: if_range_header.as_deref(),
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
