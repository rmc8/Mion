use std::path::Path;

use laravel::config::Section;
use laravel::http::{StatusCode, header};
use laravel::prelude::*;
use tokio::fs;

use crate::config::mion::Mion;
use crate::models::Podcast;
use crate::support::api_error::ApiError;
use crate::support::ssrf;
use crate::support::storage::{TempFileGuard, resolve_path};

const MAX_COVER_BYTES: usize = 5 * 1024 * 1024;
const COVER_EXTENSIONS: &[(&str, &str)] = &[
    ("jpg", "image/jpeg"),
    ("png", "image/png"),
    ("webp", "image/webp"),
    ("gif", "image/gif"),
    ("avif", "image/avif"),
];

pub async fn show(mion: Section<Mion>, Params(podcast_id): Params<u64>) -> laravel::Result<Response> {
    let base_path = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let covers_dir = resolve_path(&base_path, &mion.media_dir).join("covers");

    for &(ext, mime) in COVER_EXTENSIONS {
        let candidate = covers_dir.join(format!("{podcast_id}.{ext}"));
        if candidate.exists()
            && let Ok(bytes) = fs::read(&candidate).await
        {
            return Ok((
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, mime.to_string()),
                    (header::CACHE_CONTROL, "public, max-age=86400".to_string()),
                ],
                bytes,
            )
                .into_response());
        }
    }

    let Some(podcast) = Podcast::find(podcast_id).await? else {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    };
    let Some(image_url) = podcast.image_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(ApiError::not_found("No cover image available.").into_response());
    };

    if let Err(err) = ssrf::validate_outbound_url(image_url, mion.allow_private_urls).await {
        return Ok(ApiError::bad_request(err.to_string()).into_response());
    }

    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    {
        Ok(c) => c,
        Err(err) => {
            return Ok(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "INTERNAL_ERROR",
                err.to_string(),
            )
            .into_response());
        }
    };

    let Ok(resp) = client.get(image_url).send().await else {
        return Ok(ApiError::new(StatusCode::BAD_GATEWAY, "DOWNLOAD_FAILED", "Failed to fetch cover.").into_response());
    };
    if !resp.status().is_success() {
        return Ok(ApiError::new(StatusCode::BAD_GATEWAY, "DOWNLOAD_FAILED", "Upstream cover error.").into_response());
    }

    let ct = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    let Some((ext, mime)) = ext_and_mime(ct.as_deref(), image_url) else {
        return Ok(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "DOWNLOAD_REJECTED",
            "Unsupported cover image type.",
        )
        .into_response());
    };

    let Ok(bytes) = resp.bytes().await else {
        return Ok(ApiError::new(StatusCode::BAD_GATEWAY, "DOWNLOAD_FAILED", "Failed to read cover.").into_response());
    };
    if bytes.is_empty() || bytes.len() > MAX_COVER_BYTES {
        return Ok(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "DOWNLOAD_REJECTED",
            "Cover image size out of allowed bounds.",
        )
        .into_response());
    }

    if fs::create_dir_all(&covers_dir).await.is_ok() {
        let tmp_path = covers_dir.join(format!("{podcast_id}.{ext}.part"));
        let final_path = covers_dir.join(format!("{podcast_id}.{ext}"));
        let mut guard = TempFileGuard::new(tmp_path.clone());
        if fs::write(&tmp_path, &bytes).await.is_ok() && fs::rename(&tmp_path, &final_path).await.is_ok() {
            guard.disarm();
        }
    }

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, mime.to_string()),
            (header::CACHE_CONTROL, "public, max-age=86400".to_string()),
        ],
        bytes,
    )
        .into_response())
}

fn ext_and_mime(content_type: Option<&str>, url: &str) -> Option<(&'static str, &'static str)> {
    if let Some(ct) = content_type {
        let base = ct.split(';').next().unwrap_or(ct).trim().to_ascii_lowercase();
        match base.as_str() {
            "image/jpeg" | "image/jpg" => return Some(("jpg", "image/jpeg")),
            "image/png" => return Some(("png", "image/png")),
            "image/webp" => return Some(("webp", "image/webp")),
            "image/gif" => return Some(("gif", "image/gif")),
            "image/avif" => return Some(("avif", "image/avif")),
            _ => {}
        }
    }
    let path_part = url.split('?').next().unwrap_or(url);
    match Path::new(path_part)
        .extension()
        .and_then(|v| v.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("jpg" | "jpeg") => Some(("jpg", "image/jpeg")),
        Some("png") => Some(("png", "image/png")),
        Some("webp") => Some(("webp", "image/webp")),
        Some("gif") => Some(("gif", "image/gif")),
        Some("avif") => Some(("avif", "image/avif")),
        _ => None,
    }
}
