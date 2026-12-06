use laravel::auth::Auth;
use laravel::http::{IntoResponse, Redirect, Response};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::models::User;
use crate::password;

#[laravel::input]
#[validate(anyone)]
pub struct UpdateProfileForm {
    #[validate(one_of("under13", "13plus"))]
    pub age_group: Option<String>,
    #[validate(one_of("safe", "supersafe"))]
    pub chat_mode: Option<String>,
    #[transform(lowercase)]
    #[validate(email)]
    pub email: Option<String>,
    #[validate(max_length(1000))]
    pub blurb: Option<String>,
    pub current_password: Option<String>,
    pub new_password: Option<String>,
    pub new_password_confirmation: Option<String>,
}

pub async fn show_profile(auth: Auth<User>) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/My/Profile.aspx").into_response());
    };

    Ok(view("my.profile", data! { current_user }).into_response())
}

pub async fn update_profile(
    auth: Auth<User>,
    Valid(form): Valid<UpdateProfileForm>,
) -> laravel::Result<Response> {
    let Some(mut user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/My/Profile.aspx").into_response());
    };

    let age_group = form.age_group.unwrap_or_else(|| user.age_group.clone());
    let chat_mode = form.chat_mode.unwrap_or_else(|| user.chat_mode.clone());
    let blurb = form.blurb.unwrap_or_default();
    let email = form.email.filter(|e| !e.trim().is_empty());

    if let Some(ref new_email) = email {
        let taken = User::query()
            .filter(User::email.eq(Some(new_email.clone())) & User::id.ne(user.id))
            .exists()
            .await?;
        if taken {
            invalid!("email" => "An account with this email address already exists.");
        }
    }

    let new_pw_str = form.new_password.as_deref().unwrap_or("").trim();
    if !new_pw_str.is_empty() {
        let current_pw = form.current_password.as_deref().unwrap_or("");
        if !password::verify(current_pw, &user.password).await {
            invalid!("current_password" => "Current password is incorrect.");
        }
        if new_pw_str.len() < 4 || new_pw_str.len() > 128 {
            invalid!("new_password" => "New password must be between 4 and 128 characters.");
        }
        let confirm = form.new_password_confirmation.as_deref().unwrap_or("").trim();
        if new_pw_str != confirm {
            invalid!("new_password" => "New passwords do not match.");
        }
        let hashed = password::hash(new_pw_str).await?;
        update!(user {
            age_group,
            chat_mode,
            email,
            blurb,
            password: hashed,
        })
        .await?;
    } else {
        update!(user {
            age_group,
            chat_mode,
            email,
            blurb,
        })
        .await?;
    }

    Ok(Redirect::to("/User.aspx").into_response())
}

pub async fn show_account_balance(auth: Auth<User>) -> laravel::Result<Response> {
    let Some(mut current_user) = auth.user().await? else {
        return Ok(
            Redirect::to("/Login/Default.aspx?ReturnUrl=/My/AccountBalance.aspx").into_response(),
        );
    };

    if crate::economy::award_daily_login(current_user.id).await?
        && let Some(fresh) = User::find(current_user.id).await?
    {
        current_user = fresh;
    }

    let earnings = crate::economy::earnings_summary(current_user.id).await?;

    Ok(view("my.account_balance", data! { current_user, earnings }).into_response())
}
