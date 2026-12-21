use std::path::{Component, Path, PathBuf};

use axum::body::Body;
use laravel::config::Section;
use laravel::http::{File, StatusCode};
use laravel::prelude::*;

use crate::config::mion::Mion;
use crate::support::api_error::ApiError;

pub async fn show(mion: Section<Mion>, request: Request) -> Response {
    let path = request.path().trim_start_matches('/');

    if is_api_or_media_path(path) {
        return ApiError::not_found("Resource not found.").into_response();
    }

    let static_dir = resolve_static_dir(&mion.static_dir);

    if !path.is_empty()
        && let Some(file_path) = safe_join(&static_dir, path)
        && file_path.is_file()
    {
        return serve_static(&file_path, request).await;
    }

    let index_path = static_dir.join("index.html");
    if index_path.is_file() {
        return File::new(index_path).into_response();
    }

    (
        StatusCode::SERVICE_UNAVAILABLE,
        "Web UI build not found. Run `pnpm build` inside `web/`.",
    )
        .into_response()
}

async fn serve_static(file_path: &Path, request: Request) -> Response {
    let cache_control = if file_path
        .components()
        .any(|component| component.as_os_str() == "immutable")
    {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };

    let accept_encoding = request.header("accept-encoding").unwrap_or_default();

    for (coding, extension) in [("br", ".br"), ("gzip", ".gz")] {
        if accepts_encoding(accept_encoding, coding) {
            let mut compressed = file_path.as_os_str().to_owned();
            compressed.push(extension);
            let compressed = PathBuf::from(compressed);
            if compressed.is_file()
                && let Ok(bytes) = tokio::fs::read(&compressed).await
            {
                let response = http::Response::builder()
                    .header(http::header::CONTENT_TYPE, content_type(file_path))
                    .header(http::header::CONTENT_ENCODING, coding)
                    .header(http::header::VARY, "accept-encoding")
                    .header(http::header::CACHE_CONTROL, cache_control)
                    .header(http::header::CONTENT_LENGTH, bytes.len())
                    .body(Body::from(bytes))
                    .expect("static headers are valid");
                return Response::from_http(response);
            }
        }
    }

    File::new(file_path)
        .with_header("vary", "accept-encoding")
        .with_header("cache-control", cache_control)
        .into_response()
}

fn accepts_encoding(header: &str, coding: &str) -> bool {
    header.split(',').any(|part| {
        let mut pieces = part.split(';');
        let name = pieces.next().unwrap_or_default().trim();
        if !name.eq_ignore_ascii_case(coding) {
            return false;
        }
        !pieces.any(|parameter| {
            let parameter = parameter.trim();
            parameter == "q=0" || parameter == "q=0.0" || parameter == "q=0.00" || parameter == "q=0.000"
        })
    })
}

fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "webmanifest" => "application/manifest+json",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn is_api_or_media_path(path: &str) -> bool {
    path == "api" || path.starts_with("api/") || path == "media" || path.starts_with("media/")
}

fn resolve_static_dir(configured: &str) -> PathBuf {
    let path = PathBuf::from(configured);
    if path.is_absolute() {
        return path;
    }

    laravel::config().app.base_path.join(path)
}

fn safe_join(base: &Path, relative: &str) -> Option<PathBuf> {
    let mut joined = base.to_path_buf();

    for component in Path::new(relative).components() {
        match component {
            Component::Normal(part) => joined.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }

    Some(joined)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_join_rejects_parent_traversal() {
        let base = Path::new("/app/static");
        assert!(safe_join(base, "../secret").is_none());
        assert!(safe_join(base, "assets/../../etc/passwd").is_none());
        assert!(safe_join(base, "/etc/passwd").is_none());
    }

    #[test]
    fn safe_join_allows_normal_relative_paths() {
        let base = Path::new("/app/static");
        assert_eq!(
            safe_join(base, "_app/immutable/app.js"),
            Some(PathBuf::from("/app/static/_app/immutable/app.js"))
        );
    }

    #[test]
    fn accepts_encoding_checks_quality() {
        assert!(accepts_encoding("gzip, deflate, br", "br"));
        assert!(accepts_encoding("gzip,br;q=1.0", "br"));
        assert!(!accepts_encoding("gzip, br;q=0", "br"));
        assert!(!accepts_encoding("gzip, deflate", "br"));
        assert!(!accepts_encoding("", "gzip"));
    }

    #[test]
    fn content_types_cover_static_assets() {
        assert_eq!(content_type(Path::new("index.html")), "text/html; charset=utf-8");
        assert_eq!(content_type(Path::new("app.js")), "text/javascript; charset=utf-8");
        assert_eq!(content_type(Path::new("icon.png")), "image/png");
        assert_eq!(content_type(Path::new("file.unknown")), "application/octet-stream");
    }

    #[test]
    fn api_and_media_paths_do_not_fall_back_to_spa() {
        assert!(is_api_or_media_path("api"));
        assert!(is_api_or_media_path("api/v1/podcasts"));
        assert!(is_api_or_media_path("media/episodes/123"));
        assert!(!is_api_or_media_path("podcasts/123"));
        assert!(!is_api_or_media_path("apiary"));
    }
}
