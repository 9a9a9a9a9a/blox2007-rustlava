use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::models::User;

#[model]
pub struct ForumGroup {
    pub id: i64,
    pub name: String,
    #[default]
    pub sort_order: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many(foreign_key = "forum_group_id")]
    pub forums: HasMany<Forum>,
}

#[model]
pub struct Forum {
    pub id: i64,
    pub forum_group_id: i64,
    pub name: String,
    #[default]
    pub description: String,
    #[default]
    pub sort_order: i32,
    #[default]
    pub is_active: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "forum_group_id")]
    pub group: BelongsTo<ForumGroup>,
    #[has_many(foreign_key = "forum_id")]
    pub posts: HasMany<ForumPost>,
}

#[model]
pub struct ForumPost {
    pub id: i64,
    pub forum_id: i64,
    #[default]
    pub thread_id: i64,
    pub parent_post_id: Option<i64>,
    pub user_id: i64,
    pub subject: String,
    pub body: String,
    #[default]
    pub views: i64,
    #[default]
    pub is_pinned: bool,
    #[default]
    pub is_locked: bool,
    #[default]
    pub is_deleted: bool,
    pub last_reply_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "forum_id")]
    pub forum: BelongsTo<Forum>,
    #[belongs_to(foreign_key = "user_id")]
    pub author: BelongsTo<User>,
}
