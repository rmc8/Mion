use laravel::http::StatusCode;
use laravel::prelude::*;
use serde_json::json;

pub async fn show() -> Response {
    match laravel::db::query!("SELECT 1").scalar::<i64>().await {
        Ok(_) => (
            StatusCode::OK,
            Json(json!({ "status": "ok", "database": "ok" })),
        )
            .into_response(),
        Err(error) => {
            tracing::error!(?error, "health check database query failed");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({
                    "status": "error",
                    "database": "unavailable",
                })),
            )
                .into_response()
        }
    }
}
