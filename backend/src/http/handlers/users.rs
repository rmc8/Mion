use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use crate::models::User;
use crate::support::api_error::ApiError;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateUserRequest {
    pub disabled: Option<bool>,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }

    let users = User::query().order_by(User::id.asc()).get().await?;
    let rows: Vec<serde_json::Value> = users
        .into_iter()
        .map(|u| {
            let disabled = u.is_disabled();
            json!({
                "id": u.id,
                "name": u.name,
                "email": u.email,
                "role": u.role,
                "disabled": disabled,
            })
        })
        .collect();

    Ok(Json(rows).into_response())
}

pub async fn update_user(
    Authenticated(admin): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<UpdateUserRequest>,
) -> laravel::Result<Response> {
    if !admin.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }

    if admin.id == id && input.disabled == Some(true) {
        return Ok(ApiError::bad_request("You cannot disable your own account.").into_response());
    }

    let Some(mut target) = User::find(id).await? else {
        return Ok(ApiError::not_found("User not found.").into_response());
    };

    if let Some(disabled) = input.disabled {
        let disabled_at = if disabled { Some(laravel::now()) } else { None };
        update!(target { disabled_at }).await?;
    }

    let is_disabled = target.is_disabled();
    Ok(Json(json!({
        "id": target.id,
        "name": target.name,
        "email": target.email,
        "role": target.role,
        "disabled": is_disabled,
    }))
    .into_response())
}
