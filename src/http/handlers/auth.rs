use std::path::Path;

use laravel::auth::Auth;
use laravel::http::{IntoResponse, Redirect, Response};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use sha2::{Digest, Sha256};
use tokio::fs;
use uuid::Uuid;

use crate::economy;
use crate::models::{Asset, AssetType, PasswordResetToken, StatEventType, User};
use crate::password;

const RESET_TOKEN_TTL_SECS: i64 = 3600;

#[laravel::query]
pub struct LoginQuery {
    #[serde(alias = "ReturnUrl", alias = "returnurl")]
    pub return_url: Option<String>,
    #[serde(alias = "Logout", alias = "logout")]
    pub logout: Option<String>,
    #[serde(alias = "InviterID", alias = "inviterid")]
    pub inviter_id: Option<i64>,
    #[serde(alias = "Reset")]
    pub reset: Option<String>,
}

#[laravel::query]
pub struct ResetRequestQuery {
    #[serde(alias = "Sent")]
    pub sent: Option<String>,
}

#[laravel::query]
pub struct ResetPasswordQuery {
    pub token: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct LoginForm {
    #[validate(required)]
    pub username: String,
    #[validate(required)]
    pub password: String,
    #[serde(default)]
    pub remember: bool,
    pub return_url: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct RegisterForm {
    #[validate(
        bail,
        required,
        min_length(3),
        max_length(20),
        alpha_num,
        ascii,
        unique(User::username)
    )]
    pub username: String,
    #[validate(required, min_length(4), max_length(128), confirmed)]
    pub password: String,
    #[transform(lowercase)]
    #[validate(email, unique(User::email))]
    pub email: Option<String>,
    #[validate(one_of("under13", "13plus"))]
    pub age_group: Option<String>,
    #[validate(one_of("safe", "supersafe"))]
    pub chat_mode: Option<String>,
    pub inviter_id: Option<i64>,
    pub return_url: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct ResetRequestForm {
    #[validate(required, max_length(128))]
    pub identifier: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct ResetPasswordForm {
    #[validate(required)]
    pub token: String,
    #[validate(required, min_length(4), max_length(128), confirmed)]
    pub password: String,
}

pub fn hash_reset_token(raw: &str) -> String {
    let digest = Sha256::digest(raw.as_bytes());
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

pub async fn issue_reset_token(user_id: i64) -> laravel::Result<String> {
    let raw = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let token_hash = hash_reset_token(&raw);
    let expires_at = Timestamp::from_second(laravel::now().timestamp().as_second() + RESET_TOKEN_TTL_SECS)
        .unwrap_or_else(|_| laravel::now().timestamp());
    create!(PasswordResetToken {
        user_id,
        token_hash,
        expires_at,
        used_at: None::<Timestamp>,
    })
    .await?;
    Ok(raw)
}

pub async fn show_login(auth: Auth<User>, Query(query): Query<LoginQuery>) -> laravel::Result<Response> {
    if query.logout.is_some() {
        auth.logout().await?;
        return Ok(Redirect::to("/Default.aspx").into_response());
    }

    if auth.user().await?.is_some() {
        return Ok(redirect_target(query.return_url.as_deref()).into_response());
    }

    let return_url = sanitize_return_url(query.return_url.as_deref());
    let password_reset = query.reset.as_deref().is_some_and(|v| v == "1");

    Ok(view("auth.login", data! { return_url, password_reset }).into_response())
}

pub async fn login(auth: Auth<User>, Valid(form): Valid<LoginForm>) -> laravel::Result<Redirect> {
    let maybe_user = User::query().filter(User::username.eq(&form.username)).first().await?;

    let Some(mut user) = maybe_user else {
        password::verify_dummy(&form.password).await;
        invalid!("username" => "These credentials do not match our records.");
    };

    if !password::verify(&form.password, &user.password).await {
        invalid!("username" => "These credentials do not match our records.");
    }

    auth.login(&user).remember(form.remember).await?;

    let _ = update!(user {
        last_seen_at: Some(laravel::now().timestamp()),
    })
    .await;
    let _ = economy::award_daily_login(user.id).await;

    Ok(redirect_target(form.return_url.as_deref()))
}

pub async fn logout(auth: Auth<User>) -> laravel::Result<Redirect> {
    auth.logout().await?;
    Ok(Redirect::to("/Default.aspx"))
}

pub async fn show_register(auth: Auth<User>, Query(query): Query<LoginQuery>) -> laravel::Result<Response> {
    if auth.user().await?.is_some() {
        return Ok(Redirect::to("/User.aspx").into_response());
    }

    let return_url = sanitize_return_url(query.return_url.as_deref());
    let inviter_id = query.inviter_id;

    Ok(view("auth.register", data! { return_url, inviter_id }).into_response())
}

pub async fn register(auth: Auth<User>, Valid(form): Valid<RegisterForm>) -> laravel::Result<Redirect> {
    let email = form.email.filter(|e| !e.trim().is_empty());
    let age_group = form.age_group.unwrap_or_else(|| "13plus".to_owned());
    let chat_mode = form.chat_mode.unwrap_or_else(|| {
        if age_group == "under13" {
            "supersafe".to_owned()
        } else {
            "safe".to_owned()
        }
    });
    let password_hash = password::hash(&form.password).await?;

    let inviter = match form.inviter_id {
        Some(iid) if iid > 0 => User::find(iid).await?,
        _ => None,
    };
    let invited_by_user_id = inviter.as_ref().map(|u| u.id);

    let user = create!(User {
        username: &form.username,
        email,
        password: password_hash,
        age_group,
        chat_mode,
        robux: 0,
        invited_by_user_id,
        last_seen_at: Some(laravel::now().timestamp()),
    })
    .await?;

    if let Some(mut inv) = inviter {
        let next_invited = inv.friends_invited.saturating_add(1);
        let _ = update!(inv {
            friends_invited: next_invited,
        })
        .await;
        let _ = economy::record_stat_event(StatEventType::FriendInvited, inv.id, None).await;
        let _ = crate::badges::sync_user_badges(&inv).await;
    }

    let _ = economy::award_daily_login(user.id).await;

    let starter_name = format!("{}'s Place", user.username);
    let starter_storage = copy_template(
        "storage/app/assets/places/happy_home_in_robloxia.rbxl",
        &format!("places/user_{}_starter.rbxl", user.id),
    )
    .await;
    create!(Asset {
        creator_id: user.id,
        asset_type: AssetType::Place,
        name: &starter_name,
        description: "",
        is_public: true,
        max_players: 8,
        storage_path: starter_storage,
    })
    .await?;

    let figure_storage = copy_template(
        "storage/app/assets/templates/figure.rbxm",
        &format!("models/user_{}_figure.rbxm", user.id),
    )
    .await;
    create!(Asset {
        creator_id: user.id,
        asset_type: AssetType::Model,
        name: "Figure",
        description: "",
        is_public: false,
        storage_path: figure_storage,
    })
    .await?;

    auth.login(&user).await?;

    let install_redirect = match sanitize_return_url(form.return_url.as_deref()) {
        Some(path) => format!("/Install/Default.aspx?SignedUp=true&ReturnUrl={path}"),
        None => "/Install/Default.aspx?SignedUp=true".to_owned(),
    };
    Ok(Redirect::to(install_redirect))
}

pub async fn show_reset_password_request(
    auth: Auth<User>,
    Query(query): Query<ResetRequestQuery>,
) -> laravel::Result<Response> {
    let current_user = auth.user().await?;
    let sent = query.sent.as_deref().is_some_and(|v| v == "1");
    Ok(view("auth.reset_password_request", data! { current_user, sent }).into_response())
}

pub async fn submit_reset_password_request(
    Valid(form): Valid<ResetRequestForm>,
) -> laravel::Result<Response> {
    let needle = form.identifier.trim();
    if needle.is_empty() {
        invalid!("identifier" => "Please enter your username or email address.");
    }

    let user = if needle.contains('@') {
        User::query()
            .filter(User::email.eq(Some(needle.to_ascii_lowercase())))
            .first()
            .await?
    } else {
        User::query()
            .filter(User::username.eq(needle))
            .first()
            .await?
    };

    if let Some(target) = user {
        let raw_token = issue_reset_token(target.id).await?;
        let app_url = laravel::config().app.url.trim_end_matches('/').to_owned();
        let reset_url = format!("{app_url}/Login/ResetPassword.aspx?token={raw_token}");
        tracing::info!(
            user_id = target.id,
            username = %target.username,
            reset_url = %reset_url,
            "password reset link generated"
        );
    }

    Ok(Redirect::to("/Login/ResetPasswordRequest.aspx?Sent=1").into_response())
}

pub async fn show_reset_password(
    auth: Auth<User>,
    Query(query): Query<ResetPasswordQuery>,
) -> laravel::Result<Response> {
    let current_user = auth.user().await?;
    let token = query.token.unwrap_or_default().trim().to_owned();

    if token.is_empty() {
        return Ok(view(
            "auth.reset_password",
            data! { current_user, invalid_token => true, token => "", reset_username => "" },
        )
        .into_response());
    }

    let token_hash = hash_reset_token(&token);
    let now = laravel::now().timestamp();
    let record = PasswordResetToken::query()
        .filter(PasswordResetToken::token_hash.eq(&token_hash))
        .first()
        .await?;

    let valid_user = match record {
        Some(ref rec) if rec.used_at.is_none() && rec.expires_at.as_second() > now.as_second() => {
            User::find(rec.user_id).await?
        }
        _ => None,
    };

    let Some(target) = valid_user else {
        return Ok(view(
            "auth.reset_password",
            data! { current_user, invalid_token => true, token => "", reset_username => "" },
        )
        .into_response());
    };

    Ok(view(
        "auth.reset_password",
        data! {
            current_user,
            invalid_token => false,
            token,
            reset_username => target.username,
        },
    )
    .into_response())
}

pub async fn submit_reset_password(Valid(form): Valid<ResetPasswordForm>) -> laravel::Result<Response> {
    let token_hash = hash_reset_token(form.token.trim());
    let now = laravel::now().timestamp();

    let Some(mut record) = PasswordResetToken::query()
        .filter(PasswordResetToken::token_hash.eq(&token_hash))
        .first()
        .await?
    else {
        return Ok(Redirect::to("/Login/ResetPassword.aspx").into_response());
    };

    if record.used_at.is_some() || record.expires_at.as_second() <= now.as_second() {
        return Ok(Redirect::to("/Login/ResetPassword.aspx").into_response());
    }

    let Some(mut user) = User::find(record.user_id).await? else {
        return Ok(Redirect::to("/Login/ResetPassword.aspx").into_response());
    };

    let hashed = password::hash(&form.password).await?;
    update!(user { password: hashed }).await?;
    update!(record {
        used_at: Some(now),
    })
    .await?;

    Ok(Redirect::to("/Login/Default.aspx?Reset=1").into_response())
}

async fn copy_template(src: &str, dest_rel: &str) -> Option<String> {
    let src_path = Path::new(src);
    if !src_path.exists() {
        return None;
    }
    let dest_path = Path::new("storage/app/assets").join(dest_rel);
    if let Some(parent) = dest_path.parent() {
        let _ = fs::create_dir_all(parent).await;
    }
    fs::copy(src_path, &dest_path).await.ok()?;
    Some(dest_rel.to_owned())
}

fn sanitize_return_url(raw: Option<&str>) -> Option<String> {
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

fn redirect_target(return_url: Option<&str>) -> Redirect {
    if let Some(path) = sanitize_return_url(return_url) {
        return Redirect::to(path);
    }
    Redirect::to("/User.aspx")
}
