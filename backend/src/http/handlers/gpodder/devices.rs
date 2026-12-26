use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::models::{GpodderDevice, Subscription};
use crate::support::api_error::ApiError;

use super::auth::{authenticate_gpodder, unauthorized};
use super::{MAX_BODY_BYTES, normalize_device, parse_body};

#[derive(Debug, Deserialize, Default)]
struct DevicePayload {
    #[serde(default)]
    caption: Option<String>,
    #[serde(default, rename = "type")]
    device_type: Option<String>,
}

fn device_json(device: &GpodderDevice, subscriptions: usize) -> Value {
    json!({
        "id": device.device_id,
        "caption": device.caption,
        "type": device.device_type,
        "subscriptions": subscriptions,
        "last_sync_at": device.last_sync_at.map(laravel::time::Timestamp::as_second),
    })
}

pub(super) async fn ensure_device(user_id: u64, raw_device: &str) -> laravel::Result<GpodderDevice> {
    let device_id = normalize_device(raw_device);
    if let Some(device) =
        GpodderDevice::first_where(GpodderDevice::user_id.eq(user_id) & GpodderDevice::device_id.eq(&device_id)).await?
    {
        return Ok(device);
    }
    create!(GpodderDevice {
        user_id,
        device_id: device_id.clone(),
        caption: device_id,
        device_type: "mobile".to_string(),
    })
    .await
}

/// Ensures the device exists and records the current time as its last successful sync.
pub(super) async fn touch_device(user_id: u64, raw_device: &str) -> laravel::Result<()> {
    let device_id = normalize_device(raw_device);
    if device_id.is_empty() {
        return Ok(());
    }
    let mut device = ensure_device(user_id, &device_id).await?;
    update!(device {
        last_sync_at: Some(laravel::now())
    })
    .await?;
    Ok(())
}

async fn active_subscription_count(user_id: u64) -> laravel::Result<usize> {
    Ok(Subscription::query()
        .filter(Subscription::user_id.eq(user_id) & Subscription::deleted_at.is_null())
        .get()
        .await?
        .len())
}

/// `GET /api/2/devices/{username}` — list sync devices.
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn get_devices(Params(_username): Params<String>, request: Request) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let devices = GpodderDevice::query()
        .filter(GpodderDevice::user_id.eq(user.id))
        .order_by(GpodderDevice::id.asc())
        .get()
        .await?;
    let subscriptions = active_subscription_count(user.id).await?;
    let list: Vec<Value> = devices
        .iter()
        .map(|device| device_json(device, subscriptions))
        .collect();

    Ok(Json(json!(list)).into_response())
}

/// `POST /api/2/devices/{username}/{device}` — register or update a sync device.
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn post_device(
    Params((_username, device)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let device_id = normalize_device(&device);
    if device_id.is_empty() {
        return Ok(ApiError::bad_request("Device id is required.").into_response());
    }

    let Ok(bytes) = axum::body::to_bytes(request.into_http().into_body(), MAX_BODY_BYTES).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let payload = match parse_body::<DevicePayload>(&bytes) {
        Ok(payload) => payload,
        Err(res) => return Ok(res),
    };

    let saved = if let Some(mut existing) =
        GpodderDevice::first_where(GpodderDevice::user_id.eq(user.id) & GpodderDevice::device_id.eq(&device_id)).await?
    {
        let caption = payload.caption.unwrap_or_else(|| existing.caption.clone());
        let device_type = payload.device_type.unwrap_or_else(|| existing.device_type.clone());
        update!(existing { caption, device_type }).await?;
        existing
    } else {
        let caption = payload.caption.unwrap_or_else(|| device_id.clone());
        let device_type = payload.device_type.unwrap_or_else(|| "mobile".to_string());
        create!(GpodderDevice {
            user_id: user.id,
            device_id: device_id.clone(),
            caption,
            device_type,
        })
        .await?
    };

    let subscriptions = active_subscription_count(user.id).await?;
    Ok(Json(device_json(&saved, subscriptions)).into_response())
}

/// `PATCH /api/2/devices/{username}/{device}` — update a sync device.
///
/// # Errors
///
/// Returns a database or request-handling error when the request cannot be processed.
pub async fn patch_device(
    Params((_username, device)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    let Some(user) = authenticate_gpodder(&request).await? else {
        return Ok(unauthorized());
    };

    let device_id = normalize_device(&device);
    let Ok(bytes) = axum::body::to_bytes(request.into_http().into_body(), MAX_BODY_BYTES).await else {
        return Ok(ApiError::bad_request("Request body too large.").into_response());
    };
    let payload = match parse_body::<DevicePayload>(&bytes) {
        Ok(payload) => payload,
        Err(res) => return Ok(res),
    };

    let Some(mut existing) =
        GpodderDevice::first_where(GpodderDevice::user_id.eq(user.id) & GpodderDevice::device_id.eq(&device_id))
            .await?
    else {
        return Ok(ApiError::not_found("Device not found.").into_response());
    };

    let caption = payload.caption.unwrap_or_else(|| existing.caption.clone());
    let device_type = payload.device_type.unwrap_or_else(|| existing.device_type.clone());
    update!(existing { caption, device_type }).await?;

    let subscriptions = active_subscription_count(user.id).await?;
    Ok(Json(device_json(&existing, subscriptions)).into_response())
}
