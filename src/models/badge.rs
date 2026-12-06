use laravel::model::{BelongsTo, HasMany, model};
use laravel::prelude::Enum;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::User;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum BadgeCategory {
    Community,
    Builder,
    Combat,
    Friendship,
}

#[model]
pub struct Badge {
    pub id: i64,
    pub slug: String,
    pub name: String,
    #[default]
    pub description: String,
    #[default]
    pub category: BadgeCategory,
    pub image_path: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub awards: HasMany<UserBadge>,
}

#[model]
pub struct UserBadge {
    pub id: i64,
    pub user_id: i64,
    pub badge_id: i64,
    #[default]
    pub awarded_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub badge: BelongsTo<Badge>,
}
