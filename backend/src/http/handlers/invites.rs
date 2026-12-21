use laravel::http::StatusCode;
use laravel::model::create;
use laravel::prelude::*;
use serde_json::json;

use crate::models::{Invite, ROLE_USER, User, is_valid_role};
use crate::support::api_error::ApiError;
use crate::support::auth::generate_token;

const INVITE_PREFIX: &str = "inv_";
const DEFAULT_EXPIRY_HOURS: i64 = 72;

#[laravel::input]
#[validate(authenticated)]
pub struct CreateInviteRequest {
    pub role: Option<String>,
    pub expires_in_hours: Option<i64>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<CreateInviteRequest>,
) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }

    let role = input.role.as_deref().unwrap_or(ROLE_USER);
    if !is_valid_role(role) {
        return Ok(ApiError::bad_request("Role must be 'admin', 'manager', 'user', or 'guest'.").into_response());
    }

    let hours = input.expires_in_hours.unwrap_or(DEFAULT_EXPIRY_HOURS);
    if !(1..=720).contains(&hours) {
        return Ok(ApiError::bad_request("expires_in_hours must be between 1 and 720.").into_response());
    }

    let token = generate_token(INVITE_PREFIX);
    let expires_at = laravel::now() + hours.hours();

    let invite = create!(Invite {
        code_hash: &token.hash,
        role,
        created_by: Some(user.id),
        expires_at,
    })
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "invite": invite,
            "code": token.plaintext,
        })),
    )
        .into_response())
}
