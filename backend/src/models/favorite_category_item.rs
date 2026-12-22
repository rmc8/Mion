use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct FavoriteCategoryItem {
    pub id: u64,
    pub category_id: u64,
    pub item_type: String,
    pub item_id: u64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
