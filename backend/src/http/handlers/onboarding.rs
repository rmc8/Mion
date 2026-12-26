use laravel::prelude::*;
use serde_json::json;

use crate::models::{PodcastSetting, PushSubscription, User};

/// `GET /api/v1/onboarding` — returns progress on the first-run setup checklist.
///
/// # Errors
///
/// Returns a database error when the checklist state cannot be loaded.
pub async fn status(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let podcast_ids = crate::services::access::accessible_podcast_ids(user.id).await?;
    let step_add_podcast = !podcast_ids.is_empty();
    let step_auto_download = if podcast_ids.is_empty() {
        false
    } else {
        PodcastSetting::query()
            .filter(
                PodcastSetting::user_id.eq(user.id)
                    & PodcastSetting::podcast_id.is_in(podcast_ids)
                    & PodcastSetting::auto_download.eq(true),
            )
            .get()
            .await?
            .into_iter()
            .next()
            .is_some()
    };
    let step_notifications = PushSubscription::query()
        .filter(PushSubscription::user_id.eq(user.id))
        .get()
        .await?
        .into_iter()
        .next()
        .is_some();

    Ok(Json(json!({
        "steps": {
            "add_podcast": step_add_podcast,
            "auto_download": step_auto_download,
            "notifications": step_notifications,
        },
        "completed": step_add_podcast && step_auto_download && step_notifications,
    }))
    .into_response())
}
