use laravel::model::{BelongsTo, HasMany, model};
use laravel::prelude::Enum;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{ActiveJob, User};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AssetType {
    Place,
    Model,
    Tshirt,
    Hat,
    Decal,
    Audio,
    Mesh,
    Script,
}

#[model]
pub struct Asset {
    pub id: i64,
    pub creator_id: i64,
    pub asset_type: AssetType,
    pub name: String,
    #[default]
    pub description: String,
    #[default]
    pub is_public: bool,
    #[default]
    pub is_featured: bool,
    #[default]
    pub is_for_sale: bool,
    pub price_robux: Option<i64>,
    pub price_tickets: Option<i64>,
    #[default]
    pub max_players: i32,
    #[default]
    pub visits: i64,
    #[default]
    pub views: i64,
    #[default]
    pub favorites: i64,
    #[default]
    pub allow_copying: bool,
    #[default]
    pub allow_comments: bool,
    pub storage_path: Option<String>,
    pub thumbnail_path: Option<String>,
    #[default]
    pub moderation_status: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "creator_id")]
    pub creator: BelongsTo<User>,
    #[has_many(foreign_key = "place_id")]
    pub active_jobs: HasMany<ActiveJob>,
}

#[model]
pub struct UserAsset {
    pub id: i64,
    pub user_id: i64,
    pub asset_id: i64,
    #[default]
    pub is_equipped: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub asset: BelongsTo<Asset>,
}
