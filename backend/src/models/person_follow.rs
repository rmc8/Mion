use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct PersonFollow {
    pub id: u64,
    pub user_id: u64,
    pub person_key: String,
    pub name: String,
    pub role: Option<String>,
    pub group_name: Option<String>,
    pub href: Option<String>,
    pub img: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
