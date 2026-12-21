use std::path::{Component, Path, PathBuf};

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
        return File::new(file_path).into_response();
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
    fn api_and_media_paths_do_not_fall_back_to_spa() {
        assert!(is_api_or_media_path("api"));
        assert!(is_api_or_media_path("api/v1/podcasts"));
        assert!(is_api_or_media_path("media/episodes/123"));
        assert!(!is_api_or_media_path("podcasts/123"));
        assert!(!is_api_or_media_path("apiary"));
    }
}
