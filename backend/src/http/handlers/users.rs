use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use crate::models::{ROLE_ADMIN, User, is_valid_role};
use crate::support::api_error::ApiError;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateUserRequest {
    pub disabled: Option<bool>,
    pub role: Option<String>,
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

    if admin.id == id && (input.disabled == Some(true) || input.role.as_deref().is_some_and(|role| role != admin.role))
    {
        return Ok(ApiError::bad_request("You cannot disable or change the role of your own account.").into_response());
    }

    let Some(mut target) = User::find(id).await? else {
        return Ok(ApiError::not_found("User not found.").into_response());
    };

    if let Some(role) = input.role.as_deref() {
        let role = role.trim();
        if !is_valid_role(role) {
            return Ok(ApiError::bad_request("Role must be 'admin', 'manager', 'user', or 'guest'.").into_response());
        }
        let removes_admin = target.role == ROLE_ADMIN && !target.is_disabled() && role != ROLE_ADMIN;
        if removes_admin && !has_other_active_admin(target.id).await? {
            return Ok(ApiError::bad_request("At least one active admin is required.").into_response());
        }
        update!(target { role }).await?;
    }

    if let Some(disabled) = input.disabled {
        if disabled && target.role == ROLE_ADMIN && !target.is_disabled() && !has_other_active_admin(target.id).await? {
            return Ok(ApiError::bad_request("At least one active admin is required.").into_response());
        }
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

async fn has_other_active_admin(exclude_id: u64) -> laravel::Result<bool> {
    let admins = User::query()
        .filter(User::role.eq(ROLE_ADMIN) & User::id.ne(exclude_id) & User::disabled_at.is_null())
        .get()
        .await?;
    Ok(!admins.is_empty())
}
