use std::collections::HashMap;

use laravel::auth::Auth;
use laravel::http::{IntoResponse, Redirect, Response};
use laravel::model::update;
use laravel::prelude::*;
use serde::Serialize;

use crate::economy;
use crate::models::{
    Asset, AssetType, ForumPost, Friendship, FriendshipStatus, InboxMessage, StatEvent,
    StatEventType, User, UserAsset, UserBadge,
};

const WEEK_SECS: i64 = 7 * 86_400;

#[laravel::query]
pub struct UserQuery {
    #[serde(alias = "ID", alias = "UserID", alias = "userid")]
    pub id: Option<i64>,
    #[serde(alias = "UserName", alias = "username")]
    pub username: Option<String>,
    #[serde(alias = "PlaceID", alias = "placeid")]
    pub place_id: Option<i64>,
    #[serde(alias = "ForcePublicView", alias = "forcepublicview")]
    pub force_public_view: Option<String>,
    #[serde(alias = "ModelsPage")]
    pub models_page: Option<u64>,
    #[serde(alias = "ModelsSort")]
    pub models_sort: Option<String>,
    #[serde(alias = "Stuff")]
    pub stuff: Option<String>,
}

#[derive(Serialize)]
struct ProfileBadge {
    name: String,
    description: String,
    image_path: String,
}

#[derive(Serialize)]
struct FriendCard {
    id: i64,
    username: String,
    is_online: bool,
    online_location: String,
    last_seen: String,
}

#[derive(Serialize)]
struct FriendRequestCard {
    invitation_id: i64,
    user_id: i64,
    username: String,
    is_online: bool,
    online_location: String,
    last_seen: String,
}

#[derive(Serialize)]
struct PlaceView {
    id: i64,
    name: String,
    description: String,
    visits: i64,
    is_public: bool,
    allow_copying: bool,
    thumbnail_path: Option<String>,
}

#[derive(Serialize)]
struct ModelRow {
    id: i64,
    name: String,
    description: String,
    creator_id: i64,
    creator_name: String,
    is_public: bool,
    thumbnail_path: Option<String>,
    updated_at: String,
}

#[derive(Serialize)]
struct StuffItem {
    asset_id: i64,
    user_asset_id: i64,
    name: String,
    creator_id: i64,
    creator_name: String,
}

#[derive(Default, Serialize)]
struct WeeklyStats {
    friends: usize,
    friends_invited: usize,
    forum_posts: usize,
    profile_views: usize,
    place_visits: usize,
    model_views: usize,
    knockouts: usize,
    wipeouts: usize,
}

pub async fn show(auth: Auth<User>, Query(query): Query<UserQuery>) -> laravel::Result<Response> {
    let mut current_user = auth.user().await?;

    if let Some(ref user) = current_user
        && economy::award_daily_login(user.id).await?
        && let Some(fresh) = User::find(user.id).await?
    {
        current_user = Some(fresh);
    }

    let mut profile_user = if let Some(id) = query.id {
        let Some(user) = User::find(id).await? else {
            return Err(laravel::abort(404));
        };
        user
    } else if let Some(raw_name) = query.username.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let found = match User::query().filter(User::username.eq(raw_name)).first().await? {
            Some(user) => Some(user),
            None => User::query()
                .get()
                .await?
                .into_iter()
                .find(|u| u.username.eq_ignore_ascii_case(raw_name)),
        };
        let Some(user) = found else {
            return Err(laravel::abort(404));
        };
        user
    } else {
        match &current_user {
            Some(user) => {
                let Some(fresh) = User::find(user.id).await? else {
                    return Err(laravel::abort(404));
                };
                fresh
            }
            None => return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/User.aspx").into_response()),
        }
    };

    let viewer_is_profile_owner = current_user.as_ref().is_some_and(|u| u.id == profile_user.id);
    let viewer_is_admin = current_user.as_ref().is_some_and(|u| u.is_admin);
    if !viewer_is_admin && crate::http::handlers::membership::is_user_deleted(profile_user.id).await? {
        return Err(laravel::abort(404));
    }
    if !viewer_is_profile_owner {
        let next_views = profile_user.profile_views.saturating_add(1);
        let _ = update!(profile_user {
            profile_views: next_views,
        })
        .await;
        let _ = economy::record_stat_event(StatEventType::ProfileView, profile_user.id, None).await;
    }

    crate::badges::sync_user_badges(&profile_user).await?;

    let force_public = query
        .force_public_view
        .as_deref()
        .is_some_and(|v| v.eq_ignore_ascii_case("true") || v == "1");
    let is_own_profile = !force_public && viewer_is_profile_owner;

    let now = laravel::now().timestamp();
    let is_online = crate::presence::is_online(profile_user.id, profile_user.last_seen_at, now);
    let online_location = crate::presence::online_location_label(profile_user.id, "Website");

    let unread_messages = if is_own_profile {
        InboxMessage::query()
            .filter(
                InboxMessage::recipient_id.eq(profile_user.id)
                    & InboxMessage::is_read.eq(false)
                    & InboxMessage::is_archived.eq(false),
            )
            .count()
            .await?
    } else {
        0
    };

    let user_badges = UserBadge::query()
        .filter(UserBadge::user_id.eq(profile_user.id))
        .with(UserBadge::badge)
        .order_by(UserBadge::awarded_at.asc())
        .get()
        .await?;

    let badges: Vec<ProfileBadge> = user_badges
        .into_iter()
        .map(|ub| ProfileBadge {
            name: ub.badge.name.clone(),
            description: ub.badge.description.clone(),
            image_path: ub.badge.image_path.clone(),
        })
        .collect();

    let all_user_places = Asset::query()
        .filter(Asset::creator_id.eq(profile_user.id) & Asset::asset_type.eq(AssetType::Place))
        .order_by(Asset::id.asc())
        .get()
        .await?;
    let total_place_visits: i64 = all_user_places.iter().map(|p| p.visits).sum();
    let places: Vec<PlaceView> = all_user_places
        .into_iter()
        .filter(|p| is_own_profile || viewer_is_admin || p.moderation_status != "rejected")
        .map(|p| PlaceView {
            id: p.id,
            name: p.name,
            description: p.description,
            visits: p.visits,
            is_public: p.is_public,
            allow_copying: p.allow_copying,
            thumbnail_path: p.thumbnail_path,
        })
        .collect();

    let all_user_models = Asset::query()
        .filter(Asset::creator_id.eq(profile_user.id) & Asset::asset_type.eq(AssetType::Model))
        .get()
        .await?;
    let total_model_views: i64 = all_user_models.iter().map(|m| m.views).sum();

    let active_place_id = query
        .place_id
        .filter(|pid| places.iter().any(|p| p.id == *pid))
        .or_else(|| places.first().map(|p| p.id));

    let models_per_page: u64 = 10;
    let models_sort = match query.models_sort.as_deref() {
        Some("name") => "name",
        Some("author") => "author",
        _ => "date",
    };

    let mut models_count_q =
        Asset::query().filter(Asset::creator_id.eq(profile_user.id) & Asset::asset_type.eq(AssetType::Model));
    if !is_own_profile {
        models_count_q = models_count_q.filter(Asset::is_public.eq(true));
    }
    let models_total = models_count_q.count().await?;
    let models_total_pages = models_total.div_ceil(models_per_page).max(1);
    let models_page = query.models_page.unwrap_or(1).clamp(1, models_total_pages);
    let models_pages: Vec<u64> = (1..=models_total_pages).collect();

    let mut models_q =
        Asset::query().filter(Asset::creator_id.eq(profile_user.id) & Asset::asset_type.eq(AssetType::Model));
    if !is_own_profile {
        models_q = models_q.filter(Asset::is_public.eq(true));
    }
    models_q = match models_sort {
        "name" => models_q.order_by(Asset::name.asc()),
        "author" => models_q.order_by(Asset::id.asc()),
        _ => models_q.order_by(Asset::updated_at.desc()).order_by(Asset::id.asc()),
    };
    let models: Vec<ModelRow> = models_q
        .limit(models_per_page)
        .offset((models_page - 1) * models_per_page)
        .get()
        .await?
        .into_iter()
        .map(|m| ModelRow {
            id: m.id,
            name: m.name,
            description: m.description,
            creator_id: profile_user.id,
            creator_name: profile_user.username.clone(),
            is_public: m.is_public,
            thumbnail_path: m.thumbnail_path,
            updated_at: m.updated_at.strftime("%-m/%-d/%Y %-I:%M:%S %p").to_string(),
        })
        .collect();

    let friendships = Friendship::query()
        .filter(
            Friendship::status.eq(FriendshipStatus::Accepted)
                & (Friendship::requester_id.eq(profile_user.id) | Friendship::recipient_id.eq(profile_user.id)),
        )
        .with((Friendship::requester, Friendship::recipient))
        .order_by(Friendship::updated_at.desc())
        .get()
        .await?;

    let mut weekly = WeeklyStats::default();
    for f in &friendships {
        if now.duration_since(f.updated_at).as_secs() <= WEEK_SECS {
            weekly.friends += 1;
        }
    }

    let user_forum_posts = ForumPost::query()
        .filter(ForumPost::user_id.eq(profile_user.id) & ForumPost::is_deleted.eq(false))
        .get()
        .await?;
    let forum_posts_total = user_forum_posts.len();
    for p in &user_forum_posts {
        if now.duration_since(p.created_at).as_secs() <= WEEK_SECS {
            weekly.forum_posts += 1;
        }
    }

    let user_events = StatEvent::query()
        .filter(StatEvent::user_id.eq(profile_user.id))
        .get()
        .await?;
    for ev in user_events {
        if now.duration_since(ev.created_at).as_secs() > WEEK_SECS {
            continue;
        }
        match ev.event_type {
            StatEventType::ProfileView => weekly.profile_views += 1,
            StatEventType::ModelView => weekly.model_views += 1,
            StatEventType::PlaceVisit => weekly.place_visits += 1,
            StatEventType::Knockout => weekly.knockouts += 1,
            StatEventType::Wipeout => weekly.wipeouts += 1,
            StatEventType::FriendInvited => weekly.friends_invited += 1,
        }
    }

    let is_friend_with_profile = current_user.as_ref().is_some_and(|viewer| {
        friendships
            .iter()
            .any(|f| f.requester_id == viewer.id || f.recipient_id == viewer.id)
    });

    let friend_count = friendships.len();
    let friends: Vec<FriendCard> = friendships
        .into_iter()
        .take(6)
        .map(|f| {
            let other = if f.requester_id == profile_user.id {
                &*f.recipient
            } else {
                &*f.requester
            };
            let other_online = crate::presence::is_online(other.id, other.last_seen_at, now);
            let online_location = crate::presence::online_location_label(other.id, "Web Site");
            let last_seen = other
                .last_seen_at
                .map(|t| t.strftime("%m/%d/%Y %I:%M:%S %p").to_string())
                .unwrap_or_else(|| "Never".to_owned());
            FriendCard {
                id: other.id,
                username: other.username.clone(),
                is_online: other_online,
                online_location,
                last_seen,
            }
        })
        .collect();

    let stuff_category = match query.stuff.as_deref() {
        Some(s) if s.eq_ignore_ascii_case("shirts") => "Shirts",
        _ => "Hats",
    };
    let stuff_type = if stuff_category == "Shirts" {
        AssetType::Tshirt
    } else {
        AssetType::Hat
    };

    let owned_assets = UserAsset::query()
        .filter(UserAsset::user_id.eq(profile_user.id))
        .with(UserAsset::asset)
        .order_by(UserAsset::created_at.desc())
        .get()
        .await?;

    let mut stuff_items = Vec::new();
    let mut creator_names: HashMap<i64, String> = HashMap::new();
    creator_names.insert(profile_user.id, profile_user.username.clone());
    for ua in owned_assets {
        if ua.asset.asset_type == stuff_type {
            let creator_id = ua.asset.creator_id;
            let creator_name = if let Some(cached) = creator_names.get(&creator_id) {
                cached.clone()
            } else {
                let fetched = User::find(creator_id)
                    .await?
                    .map(|u| u.username)
                    .unwrap_or_else(|| "ROBLOX".to_owned());
                creator_names.insert(creator_id, fetched.clone());
                fetched
            };
            stuff_items.push(StuffItem {
                asset_id: ua.asset_id,
                user_asset_id: ua.id,
                name: ua.asset.name.clone(),
                creator_id,
                creator_name,
            });
        }
    }

    let friend_requests: Vec<FriendRequestCard> = if is_own_profile {
        Friendship::query()
            .filter(
                Friendship::recipient_id.eq(profile_user.id)
                    & Friendship::status.eq(FriendshipStatus::Pending),
            )
            .with(Friendship::requester)
            .order_by(Friendship::created_at.desc())
            .get()
            .await?
            .into_iter()
            .map(|f| {
                let req = &*f.requester;
                let req_online = crate::presence::is_online(req.id, req.last_seen_at, now);
                let online_location = crate::presence::online_location_label(req.id, "Web Site");
                let last_seen = req
                    .last_seen_at
                    .map(|t| t.strftime("%-m/%-d/%Y %-I:%M:%S %p").to_string())
                    .unwrap_or_else(|| "Never".to_owned());
                FriendRequestCard {
                    invitation_id: f.id,
                    user_id: req.id,
                    username: req.username.clone(),
                    is_online: req_online,
                    online_location,
                    last_seen,
                }
            })
            .collect()
    } else {
        Vec::new()
    };

    let is_image_moderator = if is_own_profile {
        crate::badges::is_image_moderator(&profile_user).await?
    } else {
        false
    };

    Ok(view(
        "users.show",
        data! {
            current_user,
            profile_user,
            is_own_profile,
            is_friend_with_profile,
            viewer_is_admin,
            is_image_moderator,
            is_online,
            online_location,
            unread_messages,
            badges,
            places,
            active_place_id,
            total_place_visits,
            total_model_views,
            forum_posts_total,
            weekly,
            models,
            models_page,
            models_total_pages,
            models_pages,
            models_sort,
            friends,
            friend_count,
            friend_requests,
            stuff_category,
            stuff_items,
        },
    )
    .into_response())
}
