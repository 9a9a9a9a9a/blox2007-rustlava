use laravel::model::{BelongsTo, model};
use laravel::prelude::Enum;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::Asset;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Starting,
    Running,
    Stopping,
    Closed,
}

#[model]
pub struct ActiveJob {
    pub id: i64,
    pub job_id: String,
    pub place_id: i64,
    pub host_address: String,
    pub port: i32,
    #[default]
    pub player_count: i32,
    #[default]
    pub max_players: i32,
    #[default]
    pub status: JobStatus,
    pub pid: Option<i32>,
    pub last_heartbeat_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "place_id")]
    pub place: BelongsTo<Asset>,
}
