use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Faker, HasMany, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{Asset, InboxMessage, UserAsset, UserBadge};

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: i64,
    #[auth(username)]
    pub username: String,
    pub email: Option<String>,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    #[default]
    pub blurb: String,
    #[default]
    pub robux: i64,
    #[default]
    pub tickets: i64,
    #[default]
    pub is_admin: bool,
    #[default]
    pub age_group: String,
    #[default]
    pub chat_mode: String,
    #[default]
    pub body_colors_json: String,
    #[default]
    pub knockouts: i64,
    #[default]
    pub wipeouts: i64,
    #[default]
    pub profile_views: i64,
    #[default]
    pub friends_invited: i64,
    pub invited_by_user_id: Option<i64>,
    pub last_seen_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many(foreign_key = "creator_id")]
    pub assets: HasMany<Asset>,
    #[has_many]
    pub owned_assets: HasMany<UserAsset>,
    #[has_many]
    pub user_badges: HasMany<UserBadge>,
    #[has_many(foreign_key = "recipient_id")]
    pub received_messages: HasMany<InboxMessage>,
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            username: fake.unique().user_name(),
            email: Some(fake.unique().email()),
            password: "password",
        })
    }
}
