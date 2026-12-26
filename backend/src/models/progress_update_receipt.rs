use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct ProgressUpdateReceipt {
    pub id: u64,
    pub user_id: u64,
    pub update_id: String,
    pub result_json: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
