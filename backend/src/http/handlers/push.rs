use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::config::mion::Mion;
use crate::models::{PushSubscription, User};
use crate::support::api_error::ApiError;
use crate::support::ssrf;

#[derive(Debug, Clone, Default, Serialize, Deserialize, laravel::validation::Validate)]
#[serde(default)]
pub struct PushKeys {
    pub p256dh: String,
    pub auth: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SubscribeRequest {
    pub endpoint: String,
    pub keys: PushKeys,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UnsubscribeRequest {
    pub endpoint: String,
}

fn subscription_json(subscription: &PushSubscription) -> serde_json::Value {
    json!({
        "id": subscription.id,
        "endpoint": subscription.endpoint,
    })
}

/// `GET /api/v1/push/config` — returns the VAPID public key used for browser push subscriptions.
///
/// # Errors
///
/// Returns a database or filesystem error when the VAPID key cannot be loaded.
pub async fn config(Authenticated(_user): Authenticated<User>, mion: Section<Mion>) -> laravel::Result<Response> {
    match crate::services::push::ensure_vapid_key(&mion).await {
        Ok((_, public_key)) => Ok(Json(json!({ "public_key": public_key })).into_response()),
        Err(message) => {
            Ok(ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "PUSH_CONFIG_FAILED", message).into_response())
        }
    }
}

/// `POST /api/v1/push/subscriptions` — registers (or refreshes) a browser push subscription.
///
/// # Errors
///
/// Returns a database error when the subscription cannot be stored.
pub async fn subscribe(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Valid(input): Valid<SubscribeRequest>,
) -> laravel::Result<Response> {
    let endpoint = input.endpoint.trim().to_string();
    if endpoint.is_empty() || endpoint.chars().count() > 2048 {
        return Ok(ApiError::bad_request("endpoint must be between 1 and 2048 characters.").into_response());
    }
    if ssrf::validate_outbound_url(&endpoint, mion.allow_private_urls)
        .await
        .is_err()
    {
        return Ok(ApiError::bad_request("endpoint must be a public http or https URL.").into_response());
    }
    let p256dh = input.keys.p256dh.trim().to_string();
    let auth = input.keys.auth.trim().to_string();
    if p256dh.is_empty() || p256dh.len() > 256 || auth.is_empty() || auth.len() > 128 {
        return Ok(ApiError::bad_request("keys.p256dh and keys.auth must be valid base64url keys.").into_response());
    }

    if let Some(mut existing) = PushSubscription::first_where(PushSubscription::endpoint.eq(&endpoint)).await? {
        update!(existing {
            user_id: user.id,
            p256dh: &p256dh,
            auth: &auth,
        })
        .await?;
        return Ok(Json(subscription_json(&existing)).into_response());
    }

    let subscription = create!(PushSubscription {
        user_id: user.id,
        endpoint: &endpoint,
        p256dh: &p256dh,
        auth: &auth,
    })
    .await?;
    Ok((StatusCode::CREATED, Json(subscription_json(&subscription))).into_response())
}

/// `POST /api/v1/push/unsubscribe` — removes the current user's subscription for an endpoint.
///
/// # Errors
///
/// Returns a database error when the subscription cannot be removed.
pub async fn unsubscribe(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<UnsubscribeRequest>,
) -> laravel::Result<Response> {
    let endpoint = input.endpoint.trim();
    if let Some(subscription) =
        PushSubscription::first_where(PushSubscription::user_id.eq(user.id) & PushSubscription::endpoint.eq(endpoint))
            .await?
    {
        subscription.delete().await?;
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `POST /api/v1/push/test` — sends a test notification to the current user's subscriptions.
///
/// # Errors
///
/// Returns a database error when subscriptions cannot be loaded.
pub async fn test(Authenticated(user): Authenticated<User>, mion: Section<Mion>) -> laravel::Result<Response> {
    let (sent, failed) = crate::services::push::send_test(&mion, user.id).await;
    Ok(Json(json!({ "sent": sent, "failed": failed })).into_response())
}
