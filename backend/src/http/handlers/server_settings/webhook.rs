use std::time::Duration;

use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use reqwest::Client;
use serde_json::json;

use crate::config::mion::Mion;
use crate::models::User;
use crate::support::api_error::ApiError;
use crate::support::ssrf;

use super::{ServerSettings, WebhookTestRequest, load_settings};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NotificationProvider {
    Generic,
    Ntfy,
    Gotify,
    Telegram,
}

struct NotificationRequest {
    target: String,
    body: Vec<u8>,
    content_type: &'static str,
}

fn notification_provider(url: &str) -> NotificationProvider {
    let Ok(parsed) = url::Url::parse(url.trim()) else {
        return NotificationProvider::Generic;
    };
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    if parsed.scheme().eq_ignore_ascii_case("ntfy") || host.contains("ntfy") {
        return NotificationProvider::Ntfy;
    }
    if host == "api.telegram.org" || host.ends_with(".api.telegram.org") {
        return NotificationProvider::Telegram;
    }
    let looks_like_gotify_endpoint =
        parsed.path().trim_end_matches('/').ends_with("/message") && parsed.query_pairs().any(|(k, _)| k == "token");
    if host.contains("gotify") || looks_like_gotify_endpoint {
        return NotificationProvider::Gotify;
    }
    NotificationProvider::Generic
}

/// Builds the provider-specific HTTP request for a webhook URL.
///
/// Generic webhooks (including Discord and Slack incoming webhooks) receive the full JSON envelope.
/// ntfy receives plain text, Gotify receives `{title, message, priority}`, and Telegram Bot API
/// URLs (with a `chat_id` query parameter) receive `{chat_id, text}`.
fn build_notification(url: &str, event: &str, message: &str) -> Result<NotificationRequest, String> {
    let target = url.trim();
    let provider = notification_provider(target);
    let content_type = match provider {
        NotificationProvider::Ntfy => "text/plain; charset=utf-8",
        _ => "application/json",
    };
    let body = match provider {
        NotificationProvider::Ntfy => {
            let parsed = url::Url::parse(target).map_err(|e| format!("Invalid webhook URL: {e}"))?;
            let normalized = if parsed.scheme().eq_ignore_ascii_case("ntfy") {
                let rest = target
                    .get(parsed.scheme().len() + 1..)
                    .ok_or_else(|| "Failed to normalize ntfy URL.".to_string())?;
                let candidate = format!("https:{rest}");
                url::Url::parse(&candidate).map_err(|e| format!("Invalid ntfy URL: {e}"))?;
                candidate
            } else {
                target.to_string()
            };
            return Ok(NotificationRequest {
                target: normalized,
                body: message.as_bytes().to_vec(),
                content_type,
            });
        }
        NotificationProvider::Gotify => {
            let payload = json!({
                "title": if event == "test" { "Mion webhook test notification" } else { "Mion" },
                "message": message,
                "priority": if event == "feed_error" { 5 } else { 3 },
            });
            serde_json::to_vec(&payload).map_err(|e| e.to_string())?
        }
        NotificationProvider::Telegram => {
            let parsed = url::Url::parse(target).map_err(|e| format!("Invalid Telegram webhook URL: {e}"))?;
            let chat_id = parsed
                .query_pairs()
                .find(|(k, _)| k == "chat_id")
                .map(|(_, v)| v.into_owned())
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| "Telegram webhook URL must include a chat_id query parameter.".to_string())?;
            let payload = json!({ "chat_id": chat_id, "text": message });
            serde_json::to_vec(&payload).map_err(|e| e.to_string())?
        }
        NotificationProvider::Generic => {
            let payload = json!({
                "event": event,
                "source": "mion",
                "text": message,
                "content": message,
                "message": message,
            });
            serde_json::to_vec(&payload).map_err(|e| e.to_string())?
        }
    };
    Ok(NotificationRequest {
        target: target.to_string(),
        body,
        content_type,
    })
}

fn build_client(allow_private: bool) -> Option<Client> {
    crate::support::http::build_client(
        allow_private,
        Duration::from_secs(10),
        "Mion/0.1 (+https://github.com/rmc8/Mion)",
    )
    .ok()
}

/// Sends a best-effort webhook notification when enabled and subscribed to `event`.
pub async fn notify_webhook(mion: &Mion, settings: &ServerSettings, event: &str, message: &str) {
    if !settings.webhook_enabled || settings.webhook_url.trim().is_empty() {
        return;
    }
    if !settings.webhook_events.iter().any(|e| e == event) {
        return;
    }
    let request = match build_notification(&settings.webhook_url, event, message) {
        Ok(request) => request,
        Err(err) => {
            tracing::warn!(event, error = %err, "Skipped webhook notification");
            return;
        }
    };
    if ssrf::validate_outbound_url(&request.target, mion.allow_private_urls)
        .await
        .is_err()
    {
        return;
    }
    let Some(client) = build_client(mion.allow_private_urls) else {
        return;
    };
    if let Err(err) = client
        .post(&request.target)
        .header(reqwest::header::CONTENT_TYPE, request.content_type)
        .body(request.body)
        .send()
        .await
    {
        tracing::warn!(event, error = %err, "Failed to deliver webhook notification");
    }
}

pub async fn test_webhook(
    Authenticated(user): Authenticated<User>,
    mion: Section<Mion>,
    Valid(input): Valid<WebhookTestRequest>,
) -> laravel::Result<Response> {
    if !user.is_admin() {
        return Ok(ApiError::forbidden("Administrator privileges are required.").into_response());
    }

    let settings = load_settings(&mion).await;
    let target = input
        .url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(settings.webhook_url.as_str());

    if target.is_empty() {
        return Ok(ApiError::bad_request("Webhook URL is required.").into_response());
    }
    let request = match build_notification(target, "test", "Mion webhook test notification") {
        Ok(request) => request,
        Err(err) => return Ok(ApiError::bad_request(err).into_response()),
    };
    if let Err(err) = ssrf::validate_outbound_url(&request.target, mion.allow_private_urls).await {
        return Ok(ApiError::bad_request(err.to_string()).into_response());
    }

    let Some(client) = build_client(mion.allow_private_urls) else {
        return Ok(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL_ERROR",
            "Failed to build HTTP client.",
        )
        .into_response());
    };

    let res = client
        .post(&request.target)
        .header(reqwest::header::CONTENT_TYPE, request.content_type)
        .body(request.body)
        .send()
        .await;

    match res {
        Ok(resp) if resp.status().is_success() => Ok(Json(json!({ "ok": true })).into_response()),
        Ok(resp) => Ok(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "WEBHOOK_FAILED",
            format!("Webhook returned HTTP {}", resp.status().as_u16()),
        )
        .into_response()),
        Err(err) => Ok(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "WEBHOOK_FAILED",
            format!("Webhook request failed: {err}"),
        )
        .into_response()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn parse_body(req: &NotificationRequest) -> Value {
        serde_json::from_slice(&req.body).expect("json body")
    }

    #[test]
    fn generic_webhook_uses_json_envelope() {
        let req = build_notification("https://hooks.example.com/webhook", "new_episode", "New episode").unwrap();
        assert_eq!(req.content_type, "application/json");
        let body = parse_body(&req);
        assert_eq!(body["event"], "new_episode");
        assert_eq!(body["text"], "New episode");
        assert_eq!(body["message"], "New episode");
        assert_eq!(body["source"], "mion");
    }

    #[test]
    fn ntfy_webhook_posts_plain_text() {
        let req = build_notification("https://ntfy.sh/mion-alerts", "new_episode", "New episode").unwrap();
        assert_eq!(req.content_type, "text/plain; charset=utf-8");
        assert_eq!(String::from_utf8(req.body).unwrap(), "New episode");
        assert_eq!(req.target, "https://ntfy.sh/mion-alerts");
    }

    #[test]
    fn ntfy_scheme_is_normalized_to_https() {
        let req = build_notification("ntfy://ntfy.sh/mion-alerts", "test", "hello").unwrap();
        assert_eq!(req.target, "https://ntfy.sh/mion-alerts");
    }

    #[test]
    fn gotify_webhook_uses_title_message_payload() {
        let req = build_notification(
            "https://gotify.example.com/message?token=secret",
            "feed_error",
            "Feed failed",
        )
        .unwrap();
        assert_eq!(req.content_type, "application/json");
        let body = parse_body(&req);
        assert_eq!(body["message"], "Feed failed");
        assert_eq!(body["priority"], 5);
        assert_eq!(body["title"], "Mion");
    }

    #[test]
    fn gotify_is_detected_by_message_path_and_token() {
        let req = build_notification(
            "https://push.example.com/message?token=secret",
            "new_episode",
            "Episode",
        )
        .unwrap();
        let body = parse_body(&req);
        assert_eq!(body["message"], "Episode");
        assert_eq!(body["priority"], 3);
    }

    #[test]
    fn telegram_webhook_requires_and_uses_chat_id() {
        let req = build_notification(
            "https://api.telegram.org/bot123:abc/sendMessage?chat_id=42",
            "new_episode",
            "New episode",
        )
        .unwrap();
        let body = parse_body(&req);
        assert_eq!(body["chat_id"], "42");
        assert_eq!(body["text"], "New episode");

        assert!(build_notification("https://api.telegram.org/bot123:abc/sendMessage", "new_episode", "x").is_err());
    }
}
