use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct PasskeyCredential {
    pub id: u64,
    pub user_id: u64,
    pub name: String,
    pub credential_id: String,
    pub public_key_cose: String,
    pub sign_count: i64,
    pub transports: Option<String>,
    pub last_used_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
