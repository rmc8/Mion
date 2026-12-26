use laravel::prelude::*;
use serde_json::json;

use crate::models::User;
use crate::support::api_error::ApiError;
use crate::support::download_jobs::{DownloadJob, cancel_job, clear_finished, list_for_user};

/// `GET /api/v1/jobs` — recent download jobs for the current user.
pub async fn index(Authenticated(user): Authenticated<User>) -> Json<Vec<DownloadJob>> {
    Json(list_for_user(user.id))
}

/// `POST /api/v1/jobs/{id}/cancel` — request cancellation of a running download job.
pub async fn cancel(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> Response {
    if cancel_job(user.id, id) {
        crate::events::publish_sync(user.id, "jobs");
        Json(json!({ "id": id, "status": "cancelled" })).into_response()
    } else {
        ApiError::not_found("Download job not found or already finished.").into_response()
    }
}

/// `DELETE /api/v1/jobs` — clear finished download jobs for the current user.
pub async fn clear(Authenticated(user): Authenticated<User>) -> Json<serde_json::Value> {
    let cleared = clear_finished(user.id);
    crate::events::publish_sync(user.id, "jobs");
    Json(json!({ "cleared": cleared }))
}
