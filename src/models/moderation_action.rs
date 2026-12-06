use laravel::model::{BelongsTo, model};
use laravel::prelude::Enum;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::User;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ModerationActionType {
    Reminder,
    Warning,
    Ban1Day,
    Ban3Days,
    Ban7Days,
    Ban14Days,
    Deleted,
}

impl ModerationActionType {
    pub fn from_code(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "reminder" => Some(Self::Reminder),
            "warning" => Some(Self::Warning),
            "ban_1_day" | "ban1day" | "1day" => Some(Self::Ban1Day),
            "ban_3_days" | "ban3days" | "3days" => Some(Self::Ban3Days),
            "ban_7_days" | "ban7days" | "7days" => Some(Self::Ban7Days),
            "ban_14_days" | "ban14days" | "14days" => Some(Self::Ban14Days),
            "deleted" | "delete" => Some(Self::Deleted),
            _ => None,
        }
    }

    pub fn heading(self) -> &'static str {
        match self {
            Self::Reminder => "Reminder",
            Self::Warning => "Warning",
            Self::Ban1Day => "Banned for 1 Day",
            Self::Ban3Days => "Banned for 3 Days",
            Self::Ban7Days => "Banned for 7 Days",
            Self::Ban14Days => "Banned for 14 Days",
            Self::Deleted => "Account Deleted",
        }
    }

    pub fn ban_days(self) -> Option<i64> {
        match self {
            Self::Ban1Day => Some(1),
            Self::Ban3Days => Some(3),
            Self::Ban7Days => Some(7),
            Self::Ban14Days => Some(14),
            _ => None,
        }
    }

    pub fn is_permanent(self) -> bool {
        matches!(self, Self::Deleted)
    }
}

#[model]
pub struct ModerationAction {
    pub id: i64,
    pub user_id: i64,
    pub moderator_id: i64,
    pub action_type: ModerationActionType,
    pub reason: String,
    #[default]
    pub source: String,
    #[default]
    pub moderator_note: String,
    pub expires_at: Option<Timestamp>,
    #[default]
    pub is_active: bool,
    pub reactivated_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "user_id")]
    pub user: BelongsTo<User>,
    #[belongs_to(foreign_key = "moderator_id")]
    pub moderator: BelongsTo<User>,
}
