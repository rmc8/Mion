use laravel::prelude::*;
use serde_json::Value;

pub(super) fn required_u64(args: &Value, name: &str) -> Result<u64, String> {
    args.get(name)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("Missing required integer parameter: {name}"))
}

pub(super) async fn response_payload(response: Response) -> Result<Value, String> {
    let status = response.status();
    let (_, body) = response.into_http().into_parts();
    let bytes = axum::body::to_bytes(body, 1024 * 1024)
        .await
        .map_err(|err| err.to_string())?;
    let value: Value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    if status.is_success() {
        Ok(value)
    } else {
        Err(format!("Request failed with status {}: {value}", status.as_u16()))
    }
}
