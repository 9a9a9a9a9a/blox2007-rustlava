use laravel::model::{BelongsTo, model};
use laravel::prelude::Enum;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::User;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum FriendshipStatus {
    Pending,
    Accepted,
    Declined,
}

#[model]
pub struct Friendship {
    pub id: i64,
    pub requester_id: i64,
    pub recipient_id: i64,
    #[default]
    pub status: FriendshipStatus,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "requester_id")]
    pub requester: BelongsTo<User>,
    #[belongs_to(foreign_key = "recipient_id")]
    pub recipient: BelongsTo<User>,
}
