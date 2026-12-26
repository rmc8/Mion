use crate::models::{PushNotification, PushPreference};

#[derive(Debug, Clone, Copy)]
pub struct PushPreferences {
    pub subscribed_shows: bool,
    pub followed_hosts: bool,
}

impl Default for PushPreferences {
    fn default() -> Self {
        Self {
            subscribed_shows: true,
            followed_hosts: true,
        }
    }
}

/// Loads the current user's push notification source preferences, defaulting to all sources.
///
/// # Errors
///
/// Returns a database error when preferences cannot be loaded.
pub async fn load_preferences(user_id: u64) -> laravel::Result<PushPreferences> {
    Ok(PushPreference::first_where(PushPreference::user_id.eq(user_id))
        .await?
        .map_or_else(PushPreferences::default, |prefs| PushPreferences {
            subscribed_shows: prefs.subscribed_shows,
            followed_hosts: prefs.followed_hosts,
        }))
}

pub struct NotificationRecord<'a> {
    pub user_id: u64,
    pub episode_id: Option<u64>,
    pub podcast_id: Option<u64>,
    pub kind: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub url: &'a str,
    pub sent: usize,
    pub failed: usize,
}

/// Records a delivery attempt in the user's notification history. Best-effort.
pub async fn record_notification(record: NotificationRecord<'_>) {
    let result = laravel::model::create!(PushNotification {
        user_id: record.user_id,
        episode_id: record.episode_id,
        podcast_id: record.podcast_id,
        kind: record.kind,
        title: record.title,
        body: record.body,
        url: record.url,
        delivered: i64::try_from(record.sent).unwrap_or(i64::MAX),
        failed: i64::try_from(record.failed).unwrap_or(i64::MAX),
    })
    .await;
    if let Err(err) = result {
        tracing::warn!(
            error = %err,
            user_id = record.user_id,
            "Failed to record push notification history"
        );
    }
}
