use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::User;

#[model]
pub struct InboxMessage {
    pub id: i64,
    pub sender_id: i64,
    pub recipient_id: i64,
    pub subject: String,
    pub body: String,
    #[default]
    pub is_read: bool,
    #[default]
    pub is_archived: bool,
    #[default]
    pub is_system: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "sender_id")]
    pub sender: BelongsTo<User>,
    #[belongs_to(foreign_key = "recipient_id")]
    pub recipient: BelongsTo<User>,
}
