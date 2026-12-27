use laravel::http::{Next, middleware};
use laravel::prelude::*;

#[middleware]
pub async fn example_middleware(request: Request, next: Next) -> Response {
    next.run(request).await
}

const MAX_SYNC_ORIGIN_LEN: usize = 128;

fn normalize_sync_origin(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.chars().take(MAX_SYNC_ORIGIN_LEN).collect())
}

/// Captures the optional `X-Mion-Device-Id` request header so sync events published while
/// handling the request carry an `origin` that lets the producing client ignore its own echo.
#[middleware]
pub async fn sync_origin_middleware(request: Request, next: Next) -> Response {
    let origin = normalize_sync_origin(request.header("x-mion-device-id"));
    crate::events::SYNC_ORIGIN.scope(origin, next.run(request)).await
}

#[cfg(test)]
mod tests {
    use super::{MAX_SYNC_ORIGIN_LEN, normalize_sync_origin};

    #[test]
    fn normalize_sync_origin_trims_and_drops_blank_values() {
        assert_eq!(normalize_sync_origin(None), None);
        assert_eq!(normalize_sync_origin(Some("   ")), None);
        assert_eq!(
            normalize_sync_origin(Some("  device-123  ")).as_deref(),
            Some("device-123")
        );
    }

    #[test]
    fn normalize_sync_origin_truncates_oversized_values_on_char_boundaries() {
        let long = format!("{}{}", "a".repeat(MAX_SYNC_ORIGIN_LEN), "日本語");
        let normalized = normalize_sync_origin(Some(&long)).unwrap_or_default();
        assert_eq!(normalized.chars().count(), MAX_SYNC_ORIGIN_LEN);

        let multibyte = "あ".repeat(MAX_SYNC_ORIGIN_LEN + 10);
        let normalized = normalize_sync_origin(Some(&multibyte)).unwrap_or_default();
        assert_eq!(normalized.chars().count(), MAX_SYNC_ORIGIN_LEN);
    }
}
