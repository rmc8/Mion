use laravel::model::model;
use laravel::time::Timestamp;

pub const API_KEY_SCOPE_FULL: &str = "full";
pub const API_KEY_SCOPE_MOBILE: &str = "mobile";
pub const API_KEY_SCOPES: [&str; 2] = [API_KEY_SCOPE_FULL, API_KEY_SCOPE_MOBILE];

#[model]
pub struct ApiKey {
    pub id: u64,
    pub user_id: u64,
    pub name: String,
    #[default]
    pub scope: String,
    pub key_prefix: String,
    #[serde(skip)]
    pub key_hash: String,
    pub last_used_at: Option<Timestamp>,
    pub revoked_at: Option<Timestamp>,
    pub expires_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl ApiKey {
    /// Returns `true` when this API key has been revoked.
    pub fn is_revoked(&self) -> bool {
        self.revoked_at.is_some()
    }

    /// Returns `true` when this API key has an expiry at or before `now_secs`.
    pub fn is_expired(&self, now_secs: i64) -> bool {
        self.expires_at
            .is_some_and(|expires_at| expires_at.as_second() <= now_secs)
    }
}
