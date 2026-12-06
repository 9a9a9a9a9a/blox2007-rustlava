use laravel::model::model;
use laravel::prelude::Enum;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AbuseTargetType {
    UserProfile,
    PrivateMessage,
    Asset,
    Place,
    InGameChat,
    ForumPost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AbuseReportStatus {
    Open,
    Resolved,
    Dismissed,
}

#[model]
pub struct AbuseReport {
    pub id: i64,
    pub reporter_id: Option<i64>,
    pub target_type: AbuseTargetType,
    pub target_id: Option<i64>,
    pub target_user_id: Option<i64>,
    pub category: String,
    #[default]
    pub comment: String,
    #[default]
    pub return_url: String,
    #[default]
    pub status: AbuseReportStatus,
    pub resolved_by: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
