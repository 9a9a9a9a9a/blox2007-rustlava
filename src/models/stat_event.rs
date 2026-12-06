use laravel::model::model;
use laravel::prelude::Enum;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum StatEventType {
    ProfileView,
    ModelView,
    PlaceVisit,
    Knockout,
    Wipeout,
    FriendInvited,
}

#[model]
pub struct StatEvent {
    pub id: i64,
    pub event_type: StatEventType,
    pub user_id: i64,
    pub asset_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
