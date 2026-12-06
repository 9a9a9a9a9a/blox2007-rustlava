use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::view::View;
use serde::Serialize;

use crate::models::{
    ActiveJob, Asset, AssetType, Friendship, FriendshipStatus, JobStatus, StatEvent,
    StatEventType, User,
};

const WEEK_SECS: i64 = 7 * 86_400;

#[laravel::query]
pub struct PlaceQuery {
    #[serde(alias = "ID", alias = "PlaceID", alias = "placeid")]
    pub id: i64,
}

#[derive(Serialize)]
struct JobRow {
    id: i64,
    job_id: String,
    player_count: i32,
    max_players: i32,
}

pub async fn show(auth: Auth<User>, Query(query): Query<PlaceQuery>) -> laravel::Result<View> {
    let current_user = auth.user().await?;

    let Some(place) = Asset::query()
        .filter(Asset::id.eq(query.id) & Asset::asset_type.eq(AssetType::Place))
        .with(Asset::creator)
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    let is_owner = current_user.as_ref().is_some_and(|u| u.id == place.creator_id);
    let can_moderate_content = match &current_user {
        Some(u) => crate::badges::is_image_moderator(u).await?,
        None => false,
    };
    let is_friend = match &current_user {
        Some(u) if !is_owner => {
            Friendship::query()
                .filter(
                    Friendship::status.eq(FriendshipStatus::Accepted)
                        & ((Friendship::requester_id.eq(u.id) & Friendship::recipient_id.eq(place.creator_id))
                            | (Friendship::requester_id.eq(place.creator_id)
                                & Friendship::recipient_id.eq(u.id))),
                )
                .exists()
                .await?
        }
        _ => false,
    };

    if place.moderation_status == "rejected" && !is_owner && !can_moderate_content {
        return Err(laravel::abort(404));
    }

    let can_visit = place.is_public || is_owner || can_moderate_content || is_friend;
    let can_visit_solo = is_owner || (can_visit && place.allow_copying);

    let creator_name = place.creator.username.clone();

    let now = laravel::now().timestamp();
    let week_visits = StatEvent::query()
        .filter(
            StatEvent::event_type.eq(StatEventType::PlaceVisit)
                & StatEvent::asset_id.eq(Some(place.id)),
        )
        .get()
        .await?
        .into_iter()
        .filter(|ev| now.duration_since(ev.created_at).as_secs() <= WEEK_SECS)
        .count();

    let jobs: Vec<JobRow> = ActiveJob::query()
        .filter(ActiveJob::place_id.eq(place.id) & ActiveJob::status.eq(JobStatus::Running))
        .order_by(ActiveJob::player_count.desc())
        .get()
        .await?
        .into_iter()
        .map(|j| JobRow {
            id: j.id,
            job_id: j.job_id,
            player_count: j.player_count,
            max_players: j.max_players,
        })
        .collect();

    Ok(view(
        "places.show",
        data! {
            current_user,
            place,
            week_visits,
            creator_name,
            is_owner,
            can_moderate_content,
            is_friend,
            can_visit,
            can_visit_solo,
            jobs,
        },
    ))
}
