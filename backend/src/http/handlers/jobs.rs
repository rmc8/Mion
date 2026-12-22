use laravel::prelude::*;

use crate::models::User;
use crate::support::download_jobs::{DownloadJob, list_for_user};

/// `GET /api/v1/jobs` — recent download jobs for the current user.
pub async fn index(Authenticated(user): Authenticated<User>) -> Json<Vec<DownloadJob>> {
    Json(list_for_user(user.id))
}
