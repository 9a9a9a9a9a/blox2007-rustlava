use laravel::auth::Auth;
use laravel::http::{IntoResponse, Redirect, Response};
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::models::{
    AbuseReport, AbuseReportStatus, AbuseTargetType, Asset, AssetType, ForumPost, InboxMessage,
    User,
};

const ABUSE_CATEGORIES: &[&str] = &[
    "Swearing",
    "Personal Information",
    "Bullying, Harassment, Hate Speech",
    "Dating",
    "Cheating/Exploiting",
    "Account Theft - Phishing, Hacking, Trading",
    "Inappropriate Content",
    "Other",
];

#[laravel::query]
pub struct AbuseQuery {
    #[serde(alias = "UserID", alias = "userid")]
    pub user_id: Option<i64>,
    #[serde(alias = "MessageID", alias = "messageid")]
    pub message_id: Option<i64>,
    #[serde(alias = "PostID", alias = "postid")]
    pub post_id: Option<i64>,
    #[serde(alias = "ID", alias = "id", alias = "AssetID", alias = "assetid")]
    pub id: Option<i64>,
    #[serde(alias = "ReturnUrl", alias = "returnurl")]
    pub return_url: Option<String>,
    #[serde(alias = "Submitted")]
    pub submitted: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct AbuseReportForm {
    #[validate(required)]
    pub category: String,
    #[validate(max_length(2000))]
    pub comment: Option<String>,
    pub return_url: Option<String>,
}

fn sanitize_return_url(raw: Option<&str>) -> String {
    let Some(candidate) = raw.map(str::trim) else {
        return "/Default.aspx".to_owned();
    };
    if candidate.starts_with('/')
        && !candidate.starts_with("//")
        && !candidate.starts_with("/\\")
        && !candidate.chars().any(|c| c.is_control())
    {
        return candidate.to_owned();
    }
    "/Default.aspx".to_owned()
}

pub async fn show_user_profile(
    auth: Auth<User>,
    Query(query): Query<AbuseQuery>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx").into_response());
    };
    let Some(uid) = query.user_id.or(query.id) else {
        return Err(laravel::abort(404));
    };
    let Some(target) = User::find(uid).await? else {
        return Err(laravel::abort(404));
    };

    let return_url = sanitize_return_url(query.return_url.as_deref());
    let submitted = query.submitted.as_deref().is_some_and(|v| v == "1");
    let form_action = format!("/AbuseReport/UserProfile.aspx?UserID={uid}");
    let target_label = format!("User Profile: {}", target.username);

    Ok(view(
        "abuse_report.show",
        data! {
            current_user,
            target_label,
            form_action,
            return_url,
            submitted,
            categories => ABUSE_CATEGORIES,
        },
    )
    .into_response())
}

pub async fn submit_user_profile(
    auth: Auth<User>,
    Query(query): Query<AbuseQuery>,
    Valid(form): Valid<AbuseReportForm>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx").into_response());
    };
    let Some(uid) = query.user_id.or(query.id) else {
        return Err(laravel::abort(404));
    };
    let Some(target) = User::find(uid).await? else {
        return Err(laravel::abort(404));
    };

    if !ABUSE_CATEGORIES.contains(&form.category.as_str()) {
        invalid!("category" => "Please select a reason for this report.");
    }

    let return_url = sanitize_return_url(form.return_url.as_deref().or(query.return_url.as_deref()));

    create!(AbuseReport {
        reporter_id: Some(current_user.id),
        target_type: AbuseTargetType::UserProfile,
        target_id: Some(target.id),
        target_user_id: Some(target.id),
        category: &form.category,
        comment: form.comment.unwrap_or_default().trim(),
        return_url: &return_url,
        status: AbuseReportStatus::Open,
        resolved_by: None::<i64>,
    })
    .await?;

    Ok(Redirect::to(format!(
        "/AbuseReport/UserProfile.aspx?UserID={uid}&Submitted=1&ReturnUrl={return_url}"
    ))
    .into_response())
}

pub async fn show_message(
    auth: Auth<User>,
    Query(query): Query<AbuseQuery>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx").into_response());
    };
    let Some(mid) = query.message_id.or(query.id) else {
        return Err(laravel::abort(404));
    };
    let Some(msg) = InboxMessage::find(mid).await? else {
        return Err(laravel::abort(404));
    };
    if msg.recipient_id != current_user.id && !current_user.is_admin {
        return Err(laravel::abort(403));
    }

    let return_url = sanitize_return_url(query.return_url.as_deref());
    let submitted = query.submitted.as_deref().is_some_and(|v| v == "1");
    let form_action = format!("/AbuseReport/Message.aspx?MessageID={mid}");
    let target_label = format!("Private Message: {}", msg.subject);

    Ok(view(
        "abuse_report.show",
        data! {
            current_user,
            target_label,
            form_action,
            return_url,
            submitted,
            categories => ABUSE_CATEGORIES,
        },
    )
    .into_response())
}

pub async fn submit_message(
    auth: Auth<User>,
    Query(query): Query<AbuseQuery>,
    Valid(form): Valid<AbuseReportForm>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx").into_response());
    };
    let Some(mid) = query.message_id.or(query.id) else {
        return Err(laravel::abort(404));
    };
    let Some(msg) = InboxMessage::find(mid).await? else {
        return Err(laravel::abort(404));
    };
    if msg.recipient_id != current_user.id && !current_user.is_admin {
        return Err(laravel::abort(403));
    }

    if !ABUSE_CATEGORIES.contains(&form.category.as_str()) {
        invalid!("category" => "Please select a reason for this report.");
    }

    let return_url = sanitize_return_url(form.return_url.as_deref().or(query.return_url.as_deref()));

    create!(AbuseReport {
        reporter_id: Some(current_user.id),
        target_type: AbuseTargetType::PrivateMessage,
        target_id: Some(msg.id),
        target_user_id: Some(msg.sender_id),
        category: &form.category,
        comment: form.comment.unwrap_or_default().trim(),
        return_url: &return_url,
        status: AbuseReportStatus::Open,
        resolved_by: None::<i64>,
    })
    .await?;

    Ok(Redirect::to(format!(
        "/AbuseReport/Message.aspx?MessageID={mid}&Submitted=1&ReturnUrl={return_url}"
    ))
    .into_response())
}

pub async fn show_asset(
    auth: Auth<User>,
    Query(query): Query<AbuseQuery>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx").into_response());
    };
    let Some(aid) = query.id else {
        return Err(laravel::abort(404));
    };
    let Some(asset) = Asset::find(aid).await? else {
        return Err(laravel::abort(404));
    };

    let return_url = sanitize_return_url(query.return_url.as_deref());
    let submitted = query.submitted.as_deref().is_some_and(|v| v == "1");
    let form_action = format!("/AbuseReport/Asset.aspx?ID={aid}");
    let kind = if asset.asset_type == AssetType::Place {
        "Place"
    } else {
        "Item"
    };
    let target_label = format!("{kind}: {}", asset.name);

    Ok(view(
        "abuse_report.show",
        data! {
            current_user,
            target_label,
            form_action,
            return_url,
            submitted,
            categories => ABUSE_CATEGORIES,
        },
    )
    .into_response())
}

pub async fn submit_asset(
    auth: Auth<User>,
    Query(query): Query<AbuseQuery>,
    Valid(form): Valid<AbuseReportForm>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx").into_response());
    };
    let Some(aid) = query.id else {
        return Err(laravel::abort(404));
    };
    let Some(asset) = Asset::find(aid).await? else {
        return Err(laravel::abort(404));
    };

    if !ABUSE_CATEGORIES.contains(&form.category.as_str()) {
        invalid!("category" => "Please select a reason for this report.");
    }

    let return_url = sanitize_return_url(form.return_url.as_deref().or(query.return_url.as_deref()));
    let target_type = if asset.asset_type == AssetType::Place {
        AbuseTargetType::Place
    } else {
        AbuseTargetType::Asset
    };

    create!(AbuseReport {
        reporter_id: Some(current_user.id),
        target_type,
        target_id: Some(asset.id),
        target_user_id: Some(asset.creator_id),
        category: &form.category,
        comment: form.comment.unwrap_or_default().trim(),
        return_url: &return_url,
        status: AbuseReportStatus::Open,
        resolved_by: None::<i64>,
    })
    .await?;

    Ok(Redirect::to(format!(
        "/AbuseReport/Asset.aspx?ID={aid}&Submitted=1&ReturnUrl={return_url}"
    ))
    .into_response())
}

pub async fn show_forum_post(
    auth: Auth<User>,
    Query(query): Query<AbuseQuery>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx").into_response());
    };
    let Some(pid) = query.post_id.or(query.id) else {
        return Err(laravel::abort(404));
    };
    let Some(post) = ForumPost::find(pid).await? else {
        return Err(laravel::abort(404));
    };

    let return_url = sanitize_return_url(query.return_url.as_deref());
    let submitted = query.submitted.as_deref().is_some_and(|v| v == "1");
    let form_action = format!("/AbuseReport/ForumPost.aspx?PostID={pid}");
    let target_label = format!("Forum Post: {}", post.subject);

    Ok(view(
        "abuse_report.show",
        data! {
            current_user,
            target_label,
            form_action,
            return_url,
            submitted,
            categories => ABUSE_CATEGORIES,
        },
    )
    .into_response())
}

pub async fn submit_forum_post(
    auth: Auth<User>,
    Query(query): Query<AbuseQuery>,
    Valid(form): Valid<AbuseReportForm>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx").into_response());
    };
    let Some(pid) = query.post_id.or(query.id) else {
        return Err(laravel::abort(404));
    };
    let Some(post) = ForumPost::find(pid).await? else {
        return Err(laravel::abort(404));
    };

    if !ABUSE_CATEGORIES.contains(&form.category.as_str()) {
        invalid!("category" => "Please select a reason for this report.");
    }

    let return_url = sanitize_return_url(form.return_url.as_deref().or(query.return_url.as_deref()));

    create!(AbuseReport {
        reporter_id: Some(current_user.id),
        target_type: AbuseTargetType::ForumPost,
        target_id: Some(post.id),
        target_user_id: Some(post.user_id),
        category: &form.category,
        comment: form.comment.unwrap_or_default().trim(),
        return_url: &return_url,
        status: AbuseReportStatus::Open,
        resolved_by: None::<i64>,
    })
    .await?;

    Ok(Redirect::to(format!(
        "/AbuseReport/ForumPost.aspx?PostID={pid}&Submitted=1&ReturnUrl={return_url}"
    ))
    .into_response())
}

pub async fn show_in_game_chat() -> laravel::Result<laravel::view::View> {
    Ok(view(
        "abuse_report.in_game_chat",
        data! {
            categories => ABUSE_CATEGORIES,
        },
    ))
}
