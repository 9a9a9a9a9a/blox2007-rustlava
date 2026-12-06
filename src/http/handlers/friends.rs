use laravel::auth::Auth;
use laravel::http::{IntoResponse, Redirect, Response};
use laravel::prelude::*;
use serde::Serialize;

use crate::models::{Friendship, FriendshipStatus, User};

const PAGE_SIZE: usize = 30;

#[laravel::query]
pub struct FriendsQuery {
    #[serde(alias = "UserID", alias = "userid", alias = "ID", alias = "id")]
    pub user_id: Option<i64>,
    #[serde(alias = "Page", alias = "p")]
    pub page: Option<usize>,
}

#[derive(Serialize)]
struct PublicFriendCard {
    id: i64,
    username: String,
    is_online: bool,
    online_location: String,
    last_seen: String,
}

pub async fn index(auth: Auth<User>, Query(query): Query<FriendsQuery>) -> laravel::Result<Response> {
    let current_user = auth.user().await?;

    let target_id = match query.user_id {
        Some(id) => id,
        None => match &current_user {
            Some(user) => user.id,
            None => return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/Friends.aspx").into_response()),
        },
    };

    let Some(profile_user) = User::find(target_id).await? else {
        return Err(laravel::abort(404));
    };

    let now = laravel::now().timestamp();
    let friendships = Friendship::query()
        .filter(
            Friendship::status.eq(FriendshipStatus::Accepted)
                & (Friendship::requester_id.eq(profile_user.id)
                    | Friendship::recipient_id.eq(profile_user.id)),
        )
        .with((Friendship::requester, Friendship::recipient))
        .order_by(Friendship::updated_at.desc())
        .get()
        .await?;

    let friend_count = friendships.len();
    let total_pages = friend_count.div_ceil(PAGE_SIZE).max(1);
    let page = query.page.unwrap_or(1).clamp(1, total_pages);
    let offset = (page - 1) * PAGE_SIZE;

    let friends: Vec<PublicFriendCard> = friendships
        .into_iter()
        .skip(offset)
        .take(PAGE_SIZE)
        .map(|f| {
            let other = if f.requester_id == profile_user.id {
                &*f.recipient
            } else {
                &*f.requester
            };
            let is_online = crate::presence::is_online(other.id, other.last_seen_at, now);
            let online_location = crate::presence::online_location_label(other.id, "Web Site");
            let last_seen = other
                .last_seen_at
                .map(|t| t.strftime("%-m/%-d/%Y %-I:%M:%S %p").to_string())
                .unwrap_or_else(|| "Never".to_owned());
            PublicFriendCard {
                id: other.id,
                username: other.username.clone(),
                is_online,
                online_location,
                last_seen,
            }
        })
        .collect();

    Ok(view(
        "friends.index",
        data! {
            current_user,
            profile_user,
            friends,
            friend_count,
            page,
            total_pages,
            has_prev => page > 1,
            has_next => page < total_pages,
            prev_page => page.saturating_sub(1),
            next_page => page + 1,
        },
    )
    .into_response())
}
