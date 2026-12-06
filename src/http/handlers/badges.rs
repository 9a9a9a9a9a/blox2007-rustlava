use std::collections::HashMap;

use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::view::View;
use serde::Serialize;

use crate::models::{Asset, AssetType, Friendship, FriendshipStatus, User};

#[derive(Serialize)]
struct PlaceRanking {
    rank: usize,
    place_id: i64,
    creator_id: i64,
    name: String,
    score: i64,
}

#[derive(Serialize)]
struct UserRanking {
    rank: usize,
    user_id: i64,
    username: String,
    score: i64,
}

pub async fn index(auth: Auth<User>) -> laravel::Result<View> {
    let current_user = auth.user().await?;

    let places = Asset::query()
        .filter(Asset::asset_type.eq(AssetType::Place) & Asset::is_public.eq(true))
        .order_by(Asset::visits.desc())
        .order_by(Asset::id.asc())
        .limit(15)
        .get()
        .await?;

    let popular_places: Vec<PlaceRanking> = places
        .into_iter()
        .enumerate()
        .map(|(idx, p)| PlaceRanking {
            rank: idx + 1,
            place_id: p.id,
            creator_id: p.creator_id,
            name: p.name,
            score: p.visits,
        })
        .collect();

    let friendships = Friendship::query()
        .filter(Friendship::status.eq(FriendshipStatus::Accepted))
        .get()
        .await?;

    let mut friend_counts: HashMap<i64, i64> = HashMap::new();
    for f in friendships {
        *friend_counts.entry(f.requester_id).or_insert(0) += 1;
        *friend_counts.entry(f.recipient_id).or_insert(0) += 1;
    }

    let users = User::query().order_by(User::id.asc()).get().await?;
    let mut friend_leaders: Vec<UserRanking> = users
        .iter()
        .map(|u| UserRanking {
            rank: 0,
            user_id: u.id,
            username: u.username.clone(),
            score: friend_counts.get(&u.id).copied().unwrap_or(0),
        })
        .collect();
    friend_leaders.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.user_id.cmp(&b.user_id)));
    friend_leaders.truncate(15);
    for (idx, row) in friend_leaders.iter_mut().enumerate() {
        row.rank = idx + 1;
    }

    let top_combatants = User::query()
        .order_by(User::knockouts.desc())
        .order_by(User::id.asc())
        .limit(15)
        .get()
        .await?;

    let combat_leaders: Vec<UserRanking> = top_combatants
        .into_iter()
        .enumerate()
        .map(|(idx, u)| UserRanking {
            rank: idx + 1,
            user_id: u.id,
            username: u.username,
            score: u.knockouts,
        })
        .collect();

    Ok(view(
        "badges.index",
        data! {
            current_user,
            popular_places,
            friend_leaders,
            combat_leaders,
        },
    ))
}
