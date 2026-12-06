use laravel::auth::Auth;
use laravel::http::{IntoResponse, Redirect, Response};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::models::{ModerationAction, ModerationActionType, User};

#[laravel::input]
#[validate(anyone)]
pub struct ReactivateForm {
    pub agree: Option<String>,
}

pub async fn active_moderation_for_user(user_id: i64) -> laravel::Result<Option<ModerationAction>> {
    ModerationAction::query()
        .filter(ModerationAction::user_id.eq(user_id) & ModerationAction::is_active.eq(true))
        .order_by(ModerationAction::id.desc())
        .first()
        .await
}

pub async fn is_user_deleted(user_id: i64) -> laravel::Result<bool> {
    Ok(active_moderation_for_user(user_id)
        .await?
        .is_some_and(|a| a.action_type == ModerationActionType::Deleted))
}

pub fn can_action_reactivate(action: &ModerationAction) -> bool {
    if action.action_type.is_permanent() {
        return false;
    }
    match action.expires_at {
        None => true,
        Some(exp) => laravel::now().timestamp() >= exp,
    }
}

pub async fn show_not_approved(auth: Auth<User>) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx").into_response());
    };
    let Some(action) = active_moderation_for_user(current_user.id).await? else {
        return Ok(Redirect::to("/User.aspx").into_response());
    };

    let heading = action.action_type.heading();
    let is_permanent = action.action_type.is_permanent();
    let can_reactivate = can_action_reactivate(&action);
    let ban_days = action.action_type.ban_days().unwrap_or(0);
    let reported_at = action
        .created_at
        .strftime("%-m/%-d/%Y %-I:%M:%S %p")
        .to_string();
    let expires_at_str = action
        .expires_at
        .map(|t| t.strftime("%-m/%-d/%Y %-I:%M:%S %p").to_string())
        .unwrap_or_default();

    Ok(view(
        "membership.not_approved",
        data! {
            current_user,
            heading,
            reason => action.reason,
            source => action.source,
            moderator_note => action.moderator_note,
            reported_at,
            is_permanent,
            can_reactivate,
            ban_days,
            expires_at_str,
        },
    )
    .into_response())
}

pub async fn reactivate_account(
    auth: Auth<User>,
    Valid(form): Valid<ReactivateForm>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx").into_response());
    };
    let Some(mut action) = active_moderation_for_user(current_user.id).await? else {
        return Ok(Redirect::to("/User.aspx").into_response());
    };
    if !can_action_reactivate(&action) {
        return Ok(Redirect::to("/Membership/NotApproved.aspx").into_response());
    }
    if form.agree.is_none() {
        invalid!("agree" => "You must agree to abide by the ROBLOX Terms of Service.");
    }

    let now = laravel::now().timestamp();
    update!(action {
        is_active: false,
        reactivated_at: Some(now),
    })
    .await?;

    Ok(Redirect::to("/User.aspx").into_response())
}

pub async fn show_legacy_closed_account(auth: Auth<User>) -> laravel::Result<Response> {
    let current_user = auth.user().await?;
    Ok(view("membership.legacy_closed_account", data! { current_user }).into_response())
}
