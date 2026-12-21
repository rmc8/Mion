use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct FavoriteEpisode {
    pub id: u64,
    pub user_id: u64,
    pub episode_id: u64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
