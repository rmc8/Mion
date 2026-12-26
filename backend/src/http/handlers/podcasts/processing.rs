use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use crate::models::{PROCESSING_MODES, Podcast, User};
use crate::support::api_error::ApiError;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateProcessingRequest {
    pub processing_mode: Option<String>,
    pub processed_feed_only: Option<bool>,
    pub skip_segments_enabled: Option<bool>,
    pub include_title_regex: Option<String>,
    pub include_description_regex: Option<String>,
    pub min_age_days: Option<i64>,
    pub max_age_days: Option<i64>,
}

/// `PATCH /api/v1/podcasts/{id}/processing` — feed processing mode and skip-segment settings.
pub async fn update_processing(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<UpdateProcessingRequest>,
) -> laravel::Result<Response> {
    if !user.can_manage_library() {
        return Ok(ApiError::forbidden("Library manager privileges are required.").into_response());
    }
    let Some(mut podcast) = Podcast::find(id).await? else {
        return Ok(ApiError::not_found("Podcast not found.").into_response());
    };

    if let Some(raw) = input.processing_mode.as_deref() {
        let mode = raw.trim();
        if !PROCESSING_MODES.contains(&mode) {
            return Ok(ApiError::bad_request(
                "processing_mode must be 'pass_through', 'mark_as_ad_chapters', or 'cut'.",
            )
            .into_response());
        }
        update!(podcast { processing_mode: mode }).await?;
    }
    if let Some(processed_feed_only) = input.processed_feed_only {
        update!(podcast { processed_feed_only }).await?;
    }
    if let Some(skip_segments_enabled) = input.skip_segments_enabled {
        update!(podcast { skip_segments_enabled }).await?;
    }
    if let Some(raw) = input.include_title_regex {
        let value = raw.trim();
        let value = if value.is_empty() {
            None
        } else {
            Some(value.to_string())
        };
        if let Some(pattern) = value.as_deref()
            && let Err(err) = regex::Regex::new(pattern)
        {
            return Ok(ApiError::bad_request(format!("Invalid include_title_regex: {err}")).into_response());
        }
        update!(podcast {
            include_title_regex: value.as_deref()
        })
        .await?;
    }
    if let Some(raw) = input.include_description_regex {
        let value = raw.trim();
        let value = if value.is_empty() {
            None
        } else {
            Some(value.to_string())
        };
        if let Some(pattern) = value.as_deref()
            && let Err(err) = regex::Regex::new(pattern)
        {
            return Ok(ApiError::bad_request(format!("Invalid include_description_regex: {err}")).into_response());
        }
        update!(podcast {
            include_description_regex: value.as_deref()
        })
        .await?;
    }
    if let Some(value) = input.min_age_days {
        if value < 0 {
            return Ok(ApiError::bad_request("min_age_days must be zero or greater.").into_response());
        }
        update!(podcast {
            min_age_days: Some(value)
        })
        .await?;
    }
    if let Some(value) = input.max_age_days {
        if value < 0 {
            return Ok(ApiError::bad_request("max_age_days must be zero or greater.").into_response());
        }
        update!(podcast {
            max_age_days: Some(value)
        })
        .await?;
    }

    Ok(Json(json!({
        "id": podcast.id,
        "processing_mode": podcast.processing_mode,
        "processed_feed_only": podcast.processed_feed_only,
        "skip_segments_enabled": podcast.skip_segments_enabled,
        "include_title_regex": podcast.include_title_regex,
        "include_description_regex": podcast.include_description_regex,
        "min_age_days": podcast.min_age_days,
        "max_age_days": podcast.max_age_days,
    }))
    .into_response())
}
