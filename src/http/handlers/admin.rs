use std::collections::{HashMap, HashSet};

use laravel::auth::Auth;
use laravel::http::{IntoResponse, Redirect, Response};
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Serialize;
use tokio::fs;

use crate::badges::{self, AUTO_BADGE_SLUGS};
use crate::gameserver;
use crate::http::middleware::maintenance_response;
use crate::maintenance;
use crate::models::{
    AbuseReport, AbuseReportStatus, AbuseTargetType, Asset, AssetType, Badge, InboxMessage,
    ModerationAction, ModerationActionType, User, UserAsset, UserBadge,
};
use crate::password;
use crate::render;

const MODERATION_REASONS: &[&str] = &[
    "Profanity",
    "Personal Information",
    "Bullying, Harassment, Hate Speech",
    "Dating",
    "Cheating/Exploiting",
    "Account Theft - Phishing, Hacking, Trading",
    "Inappropriate Content",
    "Other",
];

const MODERATION_SOURCES: &[&str] = &[
    "Website",
    "Forum",
    "Chat",
    "Private Message",
    "Profile",
    "Place",
    "Asset",
];

pub async fn show_maintenance() -> Response {
    maintenance_response()
}

#[laravel::query]
pub struct AdminQuery {
    #[serde(alias = "Tab")]
    pub tab: Option<String>,
    #[serde(alias = "Search", alias = "q")]
    pub search: Option<String>,
    #[serde(alias = "UserID", alias = "userid")]
    pub user_id: Option<i64>,
    #[serde(alias = "Notice")]
    pub notice: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct AdminActionForm {
    #[validate(required)]
    pub action: String,
    pub tab: Option<String>,
    pub user_id: Option<i64>,
    pub asset_id: Option<i64>,
    pub badge_id: Option<i64>,
    pub report_id: Option<i64>,
    pub robux: Option<i64>,
    pub visits: Option<i64>,
    pub price_robux: Option<i64>,
    #[serde(default)]
    pub is_for_sale: bool,
    pub bypass_key: Option<String>,
    pub new_password: Option<String>,
    pub mod_action_type: Option<String>,
    pub mod_reason: Option<String>,
    pub mod_source: Option<String>,
    pub mod_note: Option<String>,
    pub moderation_id: Option<i64>,
    pub moderation_status: Option<String>,
    pub return_url: Option<String>,
}

#[derive(Serialize)]
struct AdminUserRow {
    id: i64,
    username: String,
    robux: i64,
    is_admin: bool,
    badge_count: usize,
    moderation_label: String,
    created_at: String,
}

#[derive(Serialize)]
struct ManagedBadgeRow {
    id: i64,
    slug: String,
    name: String,
    image_path: String,
    owned: bool,
    is_auto: bool,
}

#[derive(Serialize)]
struct ModerationActionRow {
    id: i64,
    user_id: i64,
    username: String,
    moderator_name: String,
    action_label: String,
    reason: String,
    source: String,
    moderator_note: String,
    expires_at: String,
    is_active: bool,
    created_at: String,
}

#[derive(Serialize)]
struct ModeratedAssetRow {
    id: i64,
    asset_type: String,
    name: String,
    creator_id: i64,
    creator_name: String,
    moderation_status: String,
    created_at: String,
}

#[derive(Serialize)]
struct ManagedUser {
    id: i64,
    username: String,
    robux: i64,
    is_admin: bool,
    is_self: bool,
    place_visits: i64,
    created_at: String,
    active_moderation: Option<ModerationActionRow>,
    moderation_history: Vec<ModerationActionRow>,
    badges: Vec<ManagedBadgeRow>,
}

#[derive(Serialize)]
struct AdminPlaceRow {
    id: i64,
    name: String,
    creator_id: i64,
    creator_name: String,
    visits: i64,
    is_public: bool,
    is_featured: bool,
}

#[derive(Serialize)]
struct AdminCatalogRow {
    id: i64,
    asset_type: String,
    name: String,
    creator_id: i64,
    creator_name: String,
    price_robux: i64,
    is_for_sale: bool,
}

#[derive(Serialize)]
struct GrantableAsset {
    id: i64,
    label: String,
}

#[derive(Serialize)]
struct AdminReportRow {
    id: i64,
    reporter_id: Option<i64>,
    reporter_name: String,
    target_type: String,
    target_url: Option<String>,
    target_label: String,
    target_user_id: Option<i64>,
    target_username: Option<String>,
    category: String,
    comment: String,
    status: String,
    created_at: String,
}

fn normalize_tab(raw: Option<&str>) -> &'static str {
    match raw.map(str::to_ascii_lowercase).as_deref() {
        Some("places") => "Places",
        Some("catalog") => "Catalog",
        Some("reports") => "Reports",
        Some("moderation") => "Moderation",
        Some("maintenance") => "Maintenance",
        _ => "Users",
    }
}

fn notice_message(code: Option<&str>) -> Option<&'static str> {
    match code? {
        "robux_updated" => Some("Updated ROBUX balance."),
        "password_updated" => Some("Updated user password."),
        "password_invalid" => Some("Password must be between 4 and 128 characters."),
        "admin_updated" => Some("Updated administrator status."),
        "cannot_demote_self" => Some("Cannot remove your own admin access."),
        "cannot_reset_admin_password" => Some("Cannot reset another administrator's password."),
        "cannot_moderate_admin" => Some("Cannot moderate yourself or another administrator."),
        "moderation_applied" => Some("Applied moderation action to user."),
        "moderation_cleared" => Some("Cleared active moderation action."),
        "asset_moderated" => Some("Updated asset moderation status."),
        "badge_granted" => Some("Badge granted."),
        "badge_revoked" => Some("Badge revoked."),
        "badge_auto_only" => Some("Automatic badges are evaluated by requirements."),
        "asset_granted" => Some("Item granted to user."),
        "all_hats_granted" => Some("Granted all hats to user."),
        "avatar_cleared" => Some("Cleared avatar thumbnail cache."),
        "featured_updated" => Some("Updated featured flag."),
        "visits_updated" => Some("Updated place visits and synced creator badges."),
        "catalog_updated" => Some("Updated catalog item."),
        "asset_cleared" => Some("Cleared asset thumbnail cache."),
        "report_resolved" => Some("Marked abuse report as resolved."),
        "report_dismissed" => Some("Dismissed abuse report."),
        "badges_synced" => Some("Synced automatic badges for all users."),
        "asset_thumbs_cleared" => Some("Cleared all cached asset thumbnails."),
        "avatar_thumbs_cleared" => Some("Cleared all cached avatar thumbnails."),
        "maintenance_enabled" => Some("Site maintenance mode enabled. Non-admins now see the maintenance screen."),
        "maintenance_disabled" => Some("Site maintenance mode disabled. Site is back online."),
        "maintenance_key_updated" => Some("Updated maintenance bypass key."),
        "maintenance_key_invalid" => Some("Bypass key must be 4-64 characters using only letters, numbers, '-' or '_'."),
        "invalid_target" => Some("Invalid or unsupported target for this action."),
        _ => None,
    }
}

fn redirect_admin(tab: &str, user_id: Option<i64>, notice_code: &str) -> Response {
    let url = match user_id {
        Some(uid) => format!("/Admin/Default.aspx?Tab={tab}&UserID={uid}&Notice={notice_code}"),
        None => format!("/Admin/Default.aspx?Tab={tab}&Notice={notice_code}"),
    };
    Redirect::to(url).into_response()
}

async fn require_admin(auth: &Auth<User>) -> laravel::Result<Result<User, Response>> {
    let Some(user) = auth.user().await? else {
        return Ok(Err(
            Redirect::to("/Login/Default.aspx?ReturnUrl=/Admin/Default.aspx").into_response(),
        ));
    };
    if !user.is_admin {
        return Err(laravel::abort(403));
    }
    Ok(Ok(user))
}

fn sanitize_mod_return_url(raw: Option<&str>) -> Option<String> {
    let candidate = raw?.trim();
    if candidate.starts_with('/')
        && !candidate.starts_with("//")
        && !candidate.starts_with("/\\")
        && !candidate.chars().any(|c| c.is_control())
    {
        return Some(candidate.to_owned());
    }
    None
}

async fn apply_asset_moderation(asset_id: i64, next_status: &str) -> laravel::Result<bool> {
    let Some(mut asset) = Asset::find(asset_id).await? else {
        return Ok(false);
    };
    if next_status == "rejected" {
        update!(asset {
            moderation_status: "rejected",
            is_public: false,
            is_for_sale: false,
            is_featured: false,
        })
        .await?;
        let wearers = UserAsset::query()
            .filter(UserAsset::asset_id.eq(asset_id) & UserAsset::is_equipped.eq(true))
            .get()
            .await?;
        for mut ua in wearers {
            let uid = ua.user_id;
            let _ = update!(ua { is_equipped: false }).await;
            render::invalidate_avatar(uid).await;
        }
    } else {
        update!(asset {
            moderation_status: "approved",
            is_public: true,
        })
        .await?;
    }
    render::invalidate_asset(asset_id).await;
    Ok(true)
}

pub async fn show_moderation(
    auth: Auth<User>,
    Query(query): Query<AdminQuery>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(
            Redirect::to("/Login/Default.aspx?ReturnUrl=/Admin/Moderation/Default.aspx")
                .into_response(),
        );
    };
    if current_user.is_admin {
        return Ok(Redirect::to("/Admin/Default.aspx?Tab=Moderation").into_response());
    }
    if !badges::is_image_moderator(&current_user).await? {
        return Err(laravel::abort(403));
    }

    let notice = notice_message(query.notice.as_deref());
    let all_users = User::query().get().await?;
    let user_names: HashMap<i64, String> = all_users.into_iter().map(|u| (u.id, u.username)).collect();

    let open_reports = AbuseReport::query()
        .filter(
            AbuseReport::status.eq(AbuseReportStatus::Open)
                & (AbuseReport::target_type.eq(AbuseTargetType::Asset)
                    | AbuseReport::target_type.eq(AbuseTargetType::Place)),
        )
        .order_by(AbuseReport::id.desc())
        .limit(50)
        .get()
        .await?;

    let mut reports_rows = Vec::new();
    for r in open_reports {
        let reporter_name = r
            .reporter_id
            .and_then(|id| user_names.get(&id).cloned())
            .unwrap_or_else(|| "System / Client".to_owned());
        let (target_type, target_url, target_label) = match r.target_type {
            AbuseTargetType::Place => (
                "Place".to_owned(),
                r.target_id.map(|id| format!("/Place.aspx?id={id}")),
                format!("Place #{}", r.target_id.unwrap_or(0)),
            ),
            _ => (
                "Item".to_owned(),
                r.target_id.map(|id| format!("/Item.aspx?ID={id}")),
                format!("Item #{}", r.target_id.unwrap_or(0)),
            ),
        };
        reports_rows.push(AdminReportRow {
            id: r.id,
            reporter_id: r.reporter_id,
            reporter_name,
            target_type,
            target_url,
            target_label,
            target_user_id: r.target_user_id,
            target_username: r.target_user_id.and_then(|id| user_names.get(&id).cloned()),
            category: r.category,
            comment: r.comment,
            status: "Open".to_owned(),
            created_at: r.created_at.strftime("%-m/%-d/%Y %-I:%M %p").to_string(),
        });
    }

    let assets = Asset::query()
        .filter(
            Asset::asset_type.eq(AssetType::Tshirt)
                | Asset::asset_type.eq(AssetType::Model)
                | Asset::asset_type.eq(AssetType::Place),
        )
        .with(Asset::creator)
        .order_by(Asset::id.desc())
        .limit(60)
        .get()
        .await?;
    let mut moderated_assets = Vec::new();
    for a in assets {
        let kind = match a.asset_type {
            AssetType::Tshirt => "Shirt",
            AssetType::Model => "Model",
            AssetType::Place => "Place",
            _ => "Asset",
        };
        moderated_assets.push(ModeratedAssetRow {
            id: a.id,
            asset_type: kind.to_owned(),
            name: a.name,
            creator_id: a.creator_id,
            creator_name: a.creator.username.clone(),
            moderation_status: a.moderation_status,
            created_at: a.created_at.strftime("%-m/%-d/%Y %-I:%M %p").to_string(),
        });
    }

    Ok(view(
        "admin.image_moderation",
        data! {
            current_user,
            notice,
            reports_rows,
            moderated_assets,
        },
    )
    .into_response())
}

pub async fn image_moderation_action(
    auth: Auth<User>,
    Valid(form): Valid<AdminActionForm>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(
            Redirect::to("/Login/Default.aspx?ReturnUrl=/Admin/Moderation/Default.aspx")
                .into_response(),
        );
    };
    if !badges::is_image_moderator(&current_user).await? {
        return Err(laravel::abort(403));
    }

    let return_to = sanitize_mod_return_url(form.return_url.as_deref());
    let default_dest = |code: &str| {
        if let Some(ref url) = return_to {
            Redirect::to(url.clone()).into_response()
        } else if current_user.is_admin {
            redirect_admin("Moderation", None, code)
        } else {
            Redirect::to(format!("/Admin/Moderation/Default.aspx?Notice={code}")).into_response()
        }
    };

    match form.action.as_str() {
        "set_asset_moderation" => {
            let Some(aid) = form.asset_id else {
                return Ok(default_dest("invalid_target"));
            };
            let next_status = match form.moderation_status.as_deref() {
                Some("rejected") => "rejected",
                Some("approved") => "approved",
                _ => return Ok(default_dest("invalid_target")),
            };
            if apply_asset_moderation(aid, next_status).await? {
                Ok(default_dest("asset_moderated"))
            } else {
                Ok(default_dest("invalid_target"))
            }
        }
        "resolve_report" | "dismiss_report" => {
            let Some(rid) = form.report_id else {
                return Ok(default_dest("invalid_target"));
            };
            let Some(mut report) = AbuseReport::find(rid).await? else {
                return Ok(default_dest("invalid_target"));
            };
            if !matches!(report.target_type, AbuseTargetType::Asset | AbuseTargetType::Place) {
                return Err(laravel::abort(403));
            }
            let (status, code) = if form.action == "resolve_report" {
                (AbuseReportStatus::Resolved, "report_resolved")
            } else {
                (AbuseReportStatus::Dismissed, "report_dismissed")
            };
            update!(report {
                status,
                resolved_by: Some(current_user.id),
            })
            .await?;
            Ok(default_dest(code))
        }
        _ => Ok(default_dest("invalid_target")),
    }
}

fn format_mod_action_row(
    a: &ModerationAction,
    user_names: &HashMap<i64, String>,
) -> ModerationActionRow {
    let username = user_names
        .get(&a.user_id)
        .cloned()
        .unwrap_or_else(|| format!("User #{}", a.user_id));
    let moderator_name = user_names
        .get(&a.moderator_id)
        .cloned()
        .unwrap_or_else(|| format!("User #{}", a.moderator_id));
    let expires_at = a
        .expires_at
        .map(|t| t.strftime("%-m/%-d/%Y %-I:%M %p").to_string())
        .unwrap_or_else(|| {
            if a.action_type.is_permanent() {
                "Never".to_owned()
            } else {
                "Immediate".to_owned()
            }
        });
    ModerationActionRow {
        id: a.id,
        user_id: a.user_id,
        username,
        moderator_name,
        action_label: a.action_type.heading().to_owned(),
        reason: a.reason.clone(),
        source: a.source.clone(),
        moderator_note: a.moderator_note.clone(),
        expires_at,
        is_active: a.is_active,
        created_at: a.created_at.strftime("%-m/%-d/%Y %-I:%M %p").to_string(),
    }
}

pub async fn show(auth: Auth<User>, Query(query): Query<AdminQuery>) -> laravel::Result<Response> {
    let Some(user) = auth.user().await? else {
        return Ok(
            Redirect::to("/Login/Default.aspx?ReturnUrl=/Admin/Default.aspx").into_response(),
        );
    };
    if !user.is_admin {
        if badges::is_image_moderator(&user).await? {
            return Ok(Redirect::to("/Admin/Moderation/Default.aspx").into_response());
        }
        return Err(laravel::abort(403));
    }
    let current_user = user;

    let tab = normalize_tab(query.tab.as_deref());
    let search = query.search.unwrap_or_default().trim().to_owned();
    let notice = notice_message(query.notice.as_deref());
    let maintenance_enabled = maintenance::is_enabled();
    let maintenance_bypass_key = maintenance::bypass_key();

    let users_count = User::query().count().await?;
    let places_count = Asset::query().filter(Asset::asset_type.eq(AssetType::Place)).count().await?;
    let hats_count = Asset::query().filter(Asset::asset_type.eq(AssetType::Hat)).count().await?;
    let shirts_count = Asset::query().filter(Asset::asset_type.eq(AssetType::Tshirt)).count().await?;
    let models_count = Asset::query().filter(Asset::asset_type.eq(AssetType::Model)).count().await?;
    let messages_count = InboxMessage::query().count().await?;
    let open_reports_count = AbuseReport::query()
        .filter(AbuseReport::status.eq(AbuseReportStatus::Open))
        .count()
        .await?;
    let active_moderations_count = ModerationAction::query()
        .filter(ModerationAction::is_active.eq(true))
        .count()
        .await?;

    let mut users_rows = Vec::new();
    let mut managed_user: Option<ManagedUser> = None;
    let mut grantable_assets = Vec::new();
    let mut places_rows = Vec::new();
    let mut catalog_rows = Vec::new();
    let mut reports_rows = Vec::new();
    let mut active_moderations = Vec::new();
    let mut recent_moderations = Vec::new();
    let mut moderated_assets = Vec::new();

    match tab {
        "Users" => {
            let all_users = User::query().order_by(User::id.asc()).get().await?;
            let user_names: HashMap<i64, String> = all_users
                .iter()
                .map(|u| (u.id, u.username.clone()))
                .collect();
            let all_awards = UserBadge::query().get().await?;
            let mut badge_counts: HashMap<i64, usize> = HashMap::new();
            for award in &all_awards {
                *badge_counts.entry(award.user_id).or_insert(0) += 1;
            }
            let active_actions = ModerationAction::query()
                .filter(ModerationAction::is_active.eq(true))
                .order_by(ModerationAction::id.desc())
                .get()
                .await?;
            let mut active_by_user: HashMap<i64, String> = HashMap::new();
            for act in &active_actions {
                active_by_user
                    .entry(act.user_id)
                    .or_insert_with(|| act.action_type.heading().to_owned());
            }

            let needle = search.to_ascii_lowercase();
            for u in &all_users {
                if !needle.is_empty() && !u.username.to_ascii_lowercase().contains(&needle) {
                    continue;
                }
                users_rows.push(AdminUserRow {
                    id: u.id,
                    username: u.username.clone(),
                    robux: u.robux,
                    is_admin: u.is_admin,
                    badge_count: badge_counts.get(&u.id).copied().unwrap_or(0),
                    moderation_label: active_by_user
                        .get(&u.id)
                        .cloned()
                        .unwrap_or_else(|| "OK".to_owned()),
                    created_at: u.created_at.strftime("%-m/%-d/%Y").to_string(),
                });
            }

            if let Some(uid) = query.user_id
                && let Some(target) = User::find(uid).await?
            {
                badges::sync_user_badges(&target).await?;

                let target_places = Asset::query()
                    .filter(Asset::creator_id.eq(target.id) & Asset::asset_type.eq(AssetType::Place))
                    .get()
                    .await?;
                let place_visits: i64 = target_places.iter().map(|p| p.visits).sum();

                let owned_ids: HashSet<i64> = UserBadge::query()
                    .filter(UserBadge::user_id.eq(target.id))
                    .get()
                    .await?
                    .into_iter()
                    .map(|ub| ub.badge_id)
                    .collect();

                let all_badges = Badge::query().order_by(Badge::id.asc()).get().await?;
                let badge_rows: Vec<ManagedBadgeRow> = all_badges
                    .into_iter()
                    .map(|b| {
                        let is_auto = AUTO_BADGE_SLUGS.contains(&b.slug.as_str());
                        ManagedBadgeRow {
                            id: b.id,
                            slug: b.slug,
                            name: b.name,
                            image_path: b.image_path,
                            owned: owned_ids.contains(&b.id),
                            is_auto,
                        }
                    })
                    .collect();

                let catalog = Asset::query()
                    .filter(Asset::asset_type.eq(AssetType::Hat) | Asset::asset_type.eq(AssetType::Tshirt))
                    .order_by(Asset::asset_type.asc())
                    .order_by(Asset::name.asc())
                    .get()
                    .await?;
                grantable_assets = catalog
                    .into_iter()
                    .map(|a| {
                        let kind = if a.asset_type == AssetType::Hat { "Hat" } else { "Shirt" };
                        GrantableAsset {
                            id: a.id,
                            label: format!("[{kind}] {} (#{})", a.name, a.id),
                        }
                    })
                    .collect();

                let history_models = ModerationAction::query()
                    .filter(ModerationAction::user_id.eq(target.id))
                    .order_by(ModerationAction::id.desc())
                    .limit(25)
                    .get()
                    .await?;
                let active_moderation = history_models
                    .iter()
                    .find(|a| a.is_active)
                    .map(|a| format_mod_action_row(a, &user_names));
                let moderation_history = history_models
                    .iter()
                    .map(|a| format_mod_action_row(a, &user_names))
                    .collect();

                managed_user = Some(ManagedUser {
                    id: target.id,
                    username: target.username,
                    robux: target.robux,
                    is_admin: target.is_admin,
                    is_self: target.id == current_user.id,
                    place_visits,
                    created_at: target.created_at.strftime("%-m/%-d/%Y %-I:%M:%S %p").to_string(),
                    active_moderation,
                    moderation_history,
                    badges: badge_rows,
                });
            }
        }
        "Places" => {
            let places = Asset::query()
                .filter(Asset::asset_type.eq(AssetType::Place))
                .with(Asset::creator)
                .order_by(Asset::is_featured.desc())
                .order_by(Asset::id.asc())
                .get()
                .await?;
            for p in places {
                places_rows.push(AdminPlaceRow {
                    id: p.id,
                    name: p.name,
                    creator_id: p.creator_id,
                    creator_name: p.creator.username.clone(),
                    visits: p.visits,
                    is_public: p.is_public,
                    is_featured: p.is_featured,
                });
            }
        }
        "Catalog" => {
            let items = Asset::query()
                .filter(Asset::asset_type.eq(AssetType::Hat) | Asset::asset_type.eq(AssetType::Tshirt))
                .with(Asset::creator)
                .order_by(Asset::asset_type.asc())
                .order_by(Asset::price_robux.asc())
                .order_by(Asset::id.asc())
                .get()
                .await?;
            for item in items {
                catalog_rows.push(AdminCatalogRow {
                    id: item.id,
                    asset_type: if item.asset_type == AssetType::Hat {
                        "Hat".to_owned()
                    } else {
                        "Shirt".to_owned()
                    },
                    name: item.name,
                    creator_id: item.creator_id,
                    creator_name: item.creator.username.clone(),
                    price_robux: item.price_robux.unwrap_or(0),
                    is_for_sale: item.is_for_sale,
                });
            }
        }
        "Reports" => {
            let reports = AbuseReport::query()
                .order_by(AbuseReport::id.desc())
                .limit(100)
                .get()
                .await?;
            let all_users = User::query().get().await?;
            let user_names: HashMap<i64, String> =
                all_users.into_iter().map(|u| (u.id, u.username)).collect();

            for r in reports {
                let reporter_name = r
                    .reporter_id
                    .and_then(|id| user_names.get(&id).cloned())
                    .unwrap_or_else(|| "System / Client".to_owned());
                let (target_type, target_url, target_label) = match r.target_type {
                    AbuseTargetType::UserProfile => {
                        let url = r.target_id.map(|id| format!("/User.aspx?ID={id}"));
                        let name = r
                            .target_id
                            .and_then(|id| user_names.get(&id).cloned())
                            .unwrap_or_else(|| format!("User #{}", r.target_id.unwrap_or(0)));
                        ("User Profile".to_owned(), url, name)
                    }
                    AbuseTargetType::PrivateMessage => {
                        let sender = r
                            .target_user_id
                            .and_then(|id| user_names.get(&id).cloned())
                            .unwrap_or_else(|| "Unknown".to_owned());
                        let url = r.target_user_id.map(|id| format!("/User.aspx?ID={id}"));
                        (
                            "Private Message".to_owned(),
                            url,
                            format!("Message #{} (from {sender})", r.target_id.unwrap_or(0)),
                        )
                    }
                    AbuseTargetType::Place => {
                        let url = r.target_id.map(|id| format!("/Place.aspx?id={id}"));
                        ("Place".to_owned(), url, format!("Place #{}", r.target_id.unwrap_or(0)))
                    }
                    AbuseTargetType::Asset => {
                        let url = r.target_id.map(|id| format!("/Item.aspx?ID={id}"));
                        ("Item".to_owned(), url, format!("Item #{}", r.target_id.unwrap_or(0)))
                    }
                    AbuseTargetType::ForumPost => {
                        let url = r.target_id.map(|id| format!("/Forum/ShowPost.aspx?PostID={id}"));
                        (
                            "Forum Post".to_owned(),
                            url,
                            format!("Forum Post #{}", r.target_id.unwrap_or(0)),
                        )
                    }
                    AbuseTargetType::InGameChat => (
                        "In-Game Chat".to_owned(),
                        None,
                        "In-Game Chat Report".to_owned(),
                    ),
                };
                let status = match r.status {
                    AbuseReportStatus::Open => "Open",
                    AbuseReportStatus::Resolved => "Resolved",
                    AbuseReportStatus::Dismissed => "Dismissed",
                };
                reports_rows.push(AdminReportRow {
                    id: r.id,
                    reporter_id: r.reporter_id,
                    reporter_name,
                    target_type,
                    target_url,
                    target_label,
                    target_user_id: r.target_user_id,
                    target_username: r.target_user_id.and_then(|id| user_names.get(&id).cloned()),
                    category: r.category,
                    comment: r.comment,
                    status: status.to_owned(),
                    created_at: r.created_at.strftime("%-m/%-d/%Y %-I:%M %p").to_string(),
                });
            }
        }
        "Moderation" => {
            let all_users = User::query().get().await?;
            let user_names: HashMap<i64, String> =
                all_users.into_iter().map(|u| (u.id, u.username)).collect();

            let active_models = ModerationAction::query()
                .filter(ModerationAction::is_active.eq(true))
                .order_by(ModerationAction::id.desc())
                .get()
                .await?;
            active_moderations = active_models
                .iter()
                .map(|a| format_mod_action_row(a, &user_names))
                .collect();

            let recent_models = ModerationAction::query()
                .order_by(ModerationAction::id.desc())
                .limit(50)
                .get()
                .await?;
            recent_moderations = recent_models
                .iter()
                .map(|a| format_mod_action_row(a, &user_names))
                .collect();

            let assets = Asset::query()
                .filter(
                    Asset::asset_type.eq(AssetType::Tshirt)
                        | Asset::asset_type.eq(AssetType::Model)
                        | Asset::asset_type.eq(AssetType::Place),
                )
                .with(Asset::creator)
                .order_by(Asset::id.desc())
                .limit(60)
                .get()
                .await?;
            for a in assets {
                let kind = match a.asset_type {
                    AssetType::Tshirt => "Shirt",
                    AssetType::Model => "Model",
                    AssetType::Place => "Place",
                    _ => "Asset",
                };
                moderated_assets.push(ModeratedAssetRow {
                    id: a.id,
                    asset_type: kind.to_owned(),
                    name: a.name,
                    creator_id: a.creator_id,
                    creator_name: a.creator.username.clone(),
                    moderation_status: a.moderation_status,
                    created_at: a.created_at.strftime("%-m/%-d/%Y %-I:%M %p").to_string(),
                });
            }
        }
        _ => {}
    }

    Ok(view(
        "admin.index",
        data! {
            current_user,
            tab,
            search,
            notice,
            maintenance_enabled,
            maintenance_bypass_key,
            users_count,
            places_count,
            hats_count,
            shirts_count,
            models_count,
            messages_count,
            open_reports_count,
            active_moderations_count,
            users_rows,
            managed_user,
            grantable_assets,
            places_rows,
            catalog_rows,
            reports_rows,
            active_moderations,
            recent_moderations,
            moderated_assets,
            moderation_reasons => MODERATION_REASONS,
            moderation_sources => MODERATION_SOURCES,
        },
    )
    .into_response())
}

pub async fn action(
    auth: Auth<User>,
    Valid(form): Valid<AdminActionForm>,
) -> laravel::Result<Response> {
    let current_user = match require_admin(&auth).await? {
        Ok(user) => user,
        Err(resp) => return Ok(resp),
    };

    let tab = normalize_tab(form.tab.as_deref());

    match form.action.as_str() {
        "set_robux" => {
            let Some(uid) = form.user_id else {
                return Ok(redirect_admin("Users", None, "invalid_target"));
            };
            let Some(mut target) = User::find(uid).await? else {
                return Ok(redirect_admin("Users", None, "invalid_target"));
            };
            let robux = form.robux.unwrap_or(0).max(0);
            update!(target { robux }).await?;
            Ok(redirect_admin("Users", Some(uid), "robux_updated"))
        }
        "reset_password" => {
            let Some(uid) = form.user_id else {
                return Ok(redirect_admin("Users", None, "invalid_target"));
            };
            let Some(mut target) = User::find(uid).await? else {
                return Ok(redirect_admin("Users", None, "invalid_target"));
            };
            if target.is_admin && target.id != current_user.id {
                return Ok(redirect_admin("Users", Some(uid), "cannot_reset_admin_password"));
            }
            let new_pw = form.new_password.as_deref().unwrap_or("").trim();
            if new_pw.len() < 4 || new_pw.len() > 128 {
                return Ok(redirect_admin("Users", Some(uid), "password_invalid"));
            }
            let hashed = password::hash(new_pw).await?;
            update!(target { password: hashed }).await?;
            Ok(redirect_admin("Users", Some(uid), "password_updated"))
        }
        "toggle_admin" => {
            let Some(uid) = form.user_id else {
                return Ok(redirect_admin("Users", None, "invalid_target"));
            };
            if uid == current_user.id {
                return Ok(redirect_admin("Users", Some(uid), "cannot_demote_self"));
            }
            let Some(mut target) = User::find(uid).await? else {
                return Ok(redirect_admin("Users", None, "invalid_target"));
            };
            let next_admin = !target.is_admin;
            update!(target { is_admin: next_admin }).await?;
            badges::sync_user_badges(&target).await?;
            Ok(redirect_admin("Users", Some(uid), "admin_updated"))
        }
        "moderate_user" => {
            let Some(uid) = form.user_id else {
                return Ok(redirect_admin("Users", None, "invalid_target"));
            };
            let Some(target) = User::find(uid).await? else {
                return Ok(redirect_admin("Users", None, "invalid_target"));
            };
            if target.id == current_user.id || target.is_admin {
                return Ok(redirect_admin("Users", Some(uid), "cannot_moderate_admin"));
            }
            let Some(action_type) = form
                .mod_action_type
                .as_deref()
                .and_then(ModerationActionType::from_code)
            else {
                return Ok(redirect_admin("Users", Some(uid), "invalid_target"));
            };
            let reason = form
                .mod_reason
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Other")
                .to_owned();
            let source = form
                .mod_source
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Website")
                .to_owned();
            let moderator_note = form.mod_note.unwrap_or_default().trim().to_owned();

            let existing_active = ModerationAction::query()
                .filter(ModerationAction::user_id.eq(uid) & ModerationAction::is_active.eq(true))
                .get()
                .await?;
            for mut old_act in existing_active {
                let _ = update!(old_act { is_active: false }).await;
            }

            let now = laravel::now().timestamp();
            let expires_at = action_type.ban_days().and_then(|days| {
                laravel::time::Timestamp::from_second(now.as_second().saturating_add(days * 86_400))
                    .ok()
            });

            create!(ModerationAction {
                user_id: uid,
                moderator_id: current_user.id,
                action_type,
                reason,
                source,
                moderator_note,
                expires_at,
                is_active: true,
                reactivated_at: None::<laravel::time::Timestamp>,
            })
            .await?;

            gameserver::kick_user_from_all_jobs(uid).await;

            Ok(redirect_admin("Users", Some(uid), "moderation_applied"))
        }
        "clear_moderation" => {
            if let Some(mid) = form.moderation_id {
                let Some(mut act) = ModerationAction::find(mid).await? else {
                    return Ok(redirect_admin(tab, form.user_id, "invalid_target"));
                };
                let now = laravel::now().timestamp();
                update!(act {
                    is_active: false,
                    reactivated_at: Some(now),
                })
                .await?;
                return Ok(redirect_admin(tab, form.user_id, "moderation_cleared"));
            }
            if let Some(uid) = form.user_id {
                let now = laravel::now().timestamp();
                let active = ModerationAction::query()
                    .filter(ModerationAction::user_id.eq(uid) & ModerationAction::is_active.eq(true))
                    .get()
                    .await?;
                for mut act in active {
                    let _ = update!(act {
                        is_active: false,
                        reactivated_at: Some(now),
                    })
                    .await;
                }
                return Ok(redirect_admin(tab, Some(uid), "moderation_cleared"));
            }
            Ok(redirect_admin(tab, None, "invalid_target"))
        }
        "set_asset_moderation" => {
            let Some(aid) = form.asset_id else {
                return Ok(redirect_admin("Moderation", None, "invalid_target"));
            };
            let next_status = match form.moderation_status.as_deref() {
                Some("rejected") => "rejected",
                Some("approved") => "approved",
                _ => return Ok(redirect_admin("Moderation", None, "invalid_target")),
            };
            if apply_asset_moderation(aid, next_status).await? {
                Ok(redirect_admin("Moderation", None, "asset_moderated"))
            } else {
                Ok(redirect_admin("Moderation", None, "invalid_target"))
            }
        }
        "grant_badge" => {
            let (Some(uid), Some(bid)) = (form.user_id, form.badge_id) else {
                return Ok(redirect_admin("Users", form.user_id, "invalid_target"));
            };
            if let Some(badge) = Badge::find(bid).await?
                && !AUTO_BADGE_SLUGS.contains(&badge.slug.as_str())
            {
                badges::grant_badge(uid, bid).await?;
                return Ok(redirect_admin("Users", Some(uid), "badge_granted"));
            }
            Ok(redirect_admin("Users", Some(uid), "badge_auto_only"))
        }
        "revoke_badge" => {
            let (Some(uid), Some(bid)) = (form.user_id, form.badge_id) else {
                return Ok(redirect_admin("Users", form.user_id, "invalid_target"));
            };
            if let Some(badge) = Badge::find(bid).await?
                && !AUTO_BADGE_SLUGS.contains(&badge.slug.as_str())
            {
                badges::revoke_badge(uid, bid).await?;
                return Ok(redirect_admin("Users", Some(uid), "badge_revoked"));
            }
            Ok(redirect_admin("Users", Some(uid), "badge_auto_only"))
        }
        "grant_asset" => {
            let (Some(uid), Some(aid)) = (form.user_id, form.asset_id) else {
                return Ok(redirect_admin("Users", form.user_id, "invalid_target"));
            };
            let Some(asset) = Asset::find(aid).await? else {
                return Ok(redirect_admin("Users", Some(uid), "invalid_target"));
            };
            if !matches!(asset.asset_type, AssetType::Hat | AssetType::Tshirt) {
                return Ok(redirect_admin("Users", Some(uid), "invalid_target"));
            }
            let exists = UserAsset::query()
                .filter(UserAsset::user_id.eq(uid) & UserAsset::asset_id.eq(aid))
                .exists()
                .await?;
            if !exists {
                create!(UserAsset {
                    user_id: uid,
                    asset_id: aid,
                    is_equipped: false,
                })
                .await?;
            }
            Ok(redirect_admin("Users", Some(uid), "asset_granted"))
        }
        "grant_all_hats" => {
            let Some(uid) = form.user_id else {
                return Ok(redirect_admin("Users", None, "invalid_target"));
            };
            let hats = Asset::query()
                .filter(Asset::asset_type.eq(AssetType::Hat))
                .get()
                .await?;
            for hat in hats {
                let exists = UserAsset::query()
                    .filter(UserAsset::user_id.eq(uid) & UserAsset::asset_id.eq(hat.id))
                    .exists()
                    .await?;
                if !exists {
                    create!(UserAsset {
                        user_id: uid,
                        asset_id: hat.id,
                        is_equipped: false,
                    })
                    .await?;
                }
            }
            Ok(redirect_admin("Users", Some(uid), "all_hats_granted"))
        }
        "rerender_avatar" => {
            if let Some(uid) = form.user_id {
                render::invalidate_avatar(uid).await;
                return Ok(redirect_admin("Users", Some(uid), "avatar_cleared"));
            }
            Ok(redirect_admin("Users", None, "invalid_target"))
        }
        "toggle_featured" => {
            let Some(aid) = form.asset_id else {
                return Ok(redirect_admin("Places", None, "invalid_target"));
            };
            let Some(mut place) = Asset::find(aid).await? else {
                return Ok(redirect_admin("Places", None, "invalid_target"));
            };
            if place.asset_type != AssetType::Place {
                return Ok(redirect_admin("Places", None, "invalid_target"));
            }
            let next_featured = !place.is_featured;
            let updated_at = place.updated_at;
            update!(place { is_featured: next_featured, updated_at }).await?;
            Ok(redirect_admin("Places", None, "featured_updated"))
        }
        "set_visits" => {
            let Some(aid) = form.asset_id else {
                return Ok(redirect_admin("Places", None, "invalid_target"));
            };
            let Some(mut place) = Asset::find(aid).await? else {
                return Ok(redirect_admin("Places", None, "invalid_target"));
            };
            if place.asset_type != AssetType::Place {
                return Ok(redirect_admin("Places", None, "invalid_target"));
            }
            let creator_id = place.creator_id;
            let visits = form.visits.unwrap_or(0).max(0);
            let updated_at = place.updated_at;
            update!(place { visits, updated_at }).await?;
            if let Some(creator) = User::find(creator_id).await? {
                badges::sync_user_badges(&creator).await?;
            }
            Ok(redirect_admin("Places", None, "visits_updated"))
        }
        "update_catalog_item" => {
            let Some(aid) = form.asset_id else {
                return Ok(redirect_admin("Catalog", None, "invalid_target"));
            };
            let Some(mut item) = Asset::find(aid).await? else {
                return Ok(redirect_admin("Catalog", None, "invalid_target"));
            };
            if !matches!(item.asset_type, AssetType::Hat | AssetType::Tshirt) {
                return Ok(redirect_admin("Catalog", None, "invalid_target"));
            }
            let price = form.price_robux.unwrap_or(0).max(0);
            update!(item {
                is_for_sale: form.is_for_sale,
                price_robux: if form.is_for_sale { Some(price) } else { None },
            })
            .await?;
            Ok(redirect_admin("Catalog", None, "catalog_updated"))
        }
        "rerender_asset" => {
            if let Some(aid) = form.asset_id {
                render::invalidate_asset(aid).await;
                return Ok(redirect_admin(tab, None, "asset_cleared"));
            }
            Ok(redirect_admin(tab, None, "invalid_target"))
        }
        "toggle_maintenance" => {
            let next = !maintenance::is_enabled();
            if let Err(err) = maintenance::set_enabled(next) {
                tracing::error!(%err, "failed to toggle maintenance flag");
                return Ok(redirect_admin("Maintenance", None, "invalid_target"));
            }
            let code = if next {
                "maintenance_enabled"
            } else {
                "maintenance_disabled"
            };
            Ok(redirect_admin("Maintenance", None, code))
        }
        "set_maintenance_key" => {
            let key = form.bypass_key.unwrap_or_default().trim().to_owned();
            let valid = (4..=64).contains(&key.len())
                && key
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            if !valid {
                return Ok(redirect_admin("Maintenance", None, "maintenance_key_invalid"));
            }
            if let Err(err) = maintenance::set_bypass_key(key) {
                tracing::error!(%err, "failed to save maintenance bypass key");
                return Ok(redirect_admin("Maintenance", None, "invalid_target"));
            }
            Ok(redirect_admin("Maintenance", None, "maintenance_key_updated"))
        }
        "regenerate_maintenance_key" => {
            if let Err(err) = maintenance::regenerate_bypass_key() {
                tracing::error!(%err, "failed to regenerate maintenance bypass key");
                return Ok(redirect_admin("Maintenance", None, "invalid_target"));
            }
            Ok(redirect_admin("Maintenance", None, "maintenance_key_updated"))
        }
        "resolve_report" | "dismiss_report" => {
            let Some(rid) = form.report_id else {
                return Ok(redirect_admin("Reports", None, "invalid_target"));
            };
            let Some(mut report) = AbuseReport::find(rid).await? else {
                return Ok(redirect_admin("Reports", None, "invalid_target"));
            };
            let (status, notice_code) = if form.action == "resolve_report" {
                (AbuseReportStatus::Resolved, "report_resolved")
            } else {
                (AbuseReportStatus::Dismissed, "report_dismissed")
            };
            update!(report {
                status,
                resolved_by: Some(current_user.id),
            })
            .await?;
            Ok(redirect_admin("Reports", None, notice_code))
        }
        "sync_all_badges" => {
            let _ = badges::sync_all_users().await?;
            Ok(redirect_admin("Maintenance", None, "badges_synced"))
        }
        "clear_asset_thumbs" => {
            clear_dir_files("storage/app/thumbs/assets").await;
            Ok(redirect_admin("Maintenance", None, "asset_thumbs_cleared"))
        }
        "clear_avatar_thumbs" => {
            clear_dir_files("storage/app/thumbs/avatars").await;
            Ok(redirect_admin("Maintenance", None, "avatar_thumbs_cleared"))
        }
        _ => Ok(redirect_admin(tab, form.user_id, "invalid_target")),
    }
}

async fn clear_dir_files(dir: &str) {
    if let Ok(mut entries) = fs::read_dir(dir).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            let _ = fs::remove_file(entry.path()).await;
        }
    }
}
