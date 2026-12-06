use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct ShareInvite {
    pub id: i64,
    pub sender_id: i64,
    pub sender_name: String,
    pub recipients: String,
    #[default]
    pub message: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
