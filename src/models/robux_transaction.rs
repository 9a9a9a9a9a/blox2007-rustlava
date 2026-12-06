use laravel::model::model;
use laravel::prelude::Enum;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum RobuxTransactionKind {
    LoginAward,
    PlaceTrafficAward,
    SaleOfGoods,
    Purchase,
    AdminAdjustment,
}

#[model]
pub struct RobuxTransaction {
    pub id: i64,
    pub user_id: i64,
    pub kind: RobuxTransactionKind,
    pub amount: i64,
    pub related_asset_id: Option<i64>,
    pub related_user_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
