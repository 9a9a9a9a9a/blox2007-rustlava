use std::collections::HashMap;

use laravel::model::create;

use crate::models::{Asset, AssetType, Badge, Friendship, FriendshipStatus, User, UserBadge};

const ONE_YEAR_SECS: i64 = 365 * 86_400;

pub const AUTO_BADGE_SLUGS: &[&str] = &[
    "administrator",
    "homestead",
    "bricksmith",
    "friendship",
    "inviter",
    "combat-initiation",
    "warrior",
    "bloxxer",
    "veteran",
];

pub async fn sync_user_badges(user: &User) -> laravel::Result<()> {
    let places = Asset::query()
        .filter(Asset::creator_id.eq(user.id) & Asset::asset_type.eq(AssetType::Place))
        .get()
        .await?;
    let total_visits: i64 = places.iter().map(|p| p.visits).sum();

    let accepted_friends = Friendship::query()
        .filter(
            Friendship::status.eq(FriendshipStatus::Accepted)
                & (Friendship::requester_id.eq(user.id) | Friendship::recipient_id.eq(user.id)),
        )
        .count()
        .await?;

    let account_age_secs = laravel::now().timestamp().duration_since(user.created_at).as_secs();

    let eligibility: HashMap<&'static str, bool> = HashMap::from([
        ("administrator", user.is_admin),
        ("homestead", total_visits >= 100),
        ("bricksmith", total_visits >= 1000),
        ("friendship", accepted_friends >= 20),
        ("inviter", user.friends_invited >= 3),
        ("combat-initiation", user.knockouts >= 10),
        ("warrior", user.knockouts >= 100),
        ("bloxxer", user.knockouts >= 250 && user.knockouts > user.wipeouts),
        ("veteran", account_age_secs >= ONE_YEAR_SECS),
    ]);

    let all_badges = Badge::query().get().await?;
    let badge_by_slug: HashMap<&str, i64> = all_badges.iter().map(|b| (b.slug.as_str(), b.id)).collect();

    let current_awards = UserBadge::query()
        .filter(UserBadge::user_id.eq(user.id))
        .get()
        .await?;

    let mut award_by_badge_id: HashMap<i64, UserBadge> = HashMap::new();
    for award in current_awards {
        award_by_badge_id.insert(award.badge_id, award);
    }

    for (&slug, &qualified) in &eligibility {
        let Some(&badge_id) = badge_by_slug.get(slug) else {
            continue;
        };

        if qualified {
            if !award_by_badge_id.contains_key(&badge_id) {
                create!(UserBadge {
                    user_id: user.id,
                    badge_id,
                })
                .await?;
            }
        } else if let Some(existing) = award_by_badge_id.remove(&badge_id) {
            existing.delete().await?;
        }
    }

    Ok(())
}

pub async fn sync_all_users() -> laravel::Result<usize> {
    let users = User::query().order_by(User::id.asc()).get().await?;
    let count = users.len();
    for user in &users {
        sync_user_badges(user).await?;
    }
    Ok(count)
}

pub async fn grant_badge(user_id: i64, badge_id: i64) -> laravel::Result<()> {
    let exists = UserBadge::query()
        .filter(UserBadge::user_id.eq(user_id) & UserBadge::badge_id.eq(badge_id))
        .exists()
        .await?;

    if !exists {
        create!(UserBadge { user_id, badge_id }).await?;
    }

    Ok(())
}

pub async fn revoke_badge(user_id: i64, badge_id: i64) -> laravel::Result<()> {
    let awards = UserBadge::query()
        .filter(UserBadge::user_id.eq(user_id) & UserBadge::badge_id.eq(badge_id))
        .get()
        .await?;

    for award in awards {
        award.delete().await?;
    }

    Ok(())
}

pub async fn user_has_badge(user_id: i64, slug: &str) -> laravel::Result<bool> {
    let Some(badge) = Badge::query().filter(Badge::slug.eq(slug)).first().await? else {
        return Ok(false);
    };
    UserBadge::query()
        .filter(UserBadge::user_id.eq(user_id) & UserBadge::badge_id.eq(badge.id))
        .exists()
        .await
}

pub async fn is_image_moderator(user: &User) -> laravel::Result<bool> {
    if user.is_admin {
        return Ok(true);
    }
    user_has_badge(user.id, "image-moderator").await
}
