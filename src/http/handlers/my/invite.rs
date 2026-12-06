use laravel::auth::Auth;
use laravel::http::{IntoResponse, Redirect, Response};
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::models::{ShareInvite, User};

#[laravel::query]
pub struct InviteQuery {
    #[serde(alias = "Sent")]
    pub sent: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct InviteForm {
    #[validate(required, max_length(100))]
    pub name: String,
    #[validate(required, max_length(1000))]
    pub recipients: String,
    #[validate(max_length(2000))]
    pub message: Option<String>,
}

pub async fn show(auth: Auth<User>, Query(query): Query<InviteQuery>) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(
            Redirect::to("/Login/Default.aspx?ReturnUrl=/My/InviteAFriend.aspx").into_response(),
        );
    };

    let sent = query.sent.as_deref().is_some_and(|v| v == "1");
    let app_url = laravel::config().app.url.trim_end_matches('/').to_owned();
    let invite_link = format!("{app_url}/Login/New.aspx?InviterID={}", current_user.id);

    Ok(view(
        "my.invite_a_friend",
        data! {
            current_user,
            sent,
            invite_link,
        },
    )
    .into_response())
}

pub async fn send(auth: Auth<User>, Valid(form): Valid<InviteForm>) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(
            Redirect::to("/Login/Default.aspx?ReturnUrl=/My/InviteAFriend.aspx").into_response(),
        );
    };

    let sender_name = form.name.trim().to_owned();
    let recipients = form.recipients.trim().to_owned();
    let message = form.message.unwrap_or_default().trim().to_owned();

    if sender_name.is_empty() {
        invalid!("name" => "Please enter your name.");
    }
    if recipients.is_empty() {
        invalid!("recipients" => "Please enter at least one email address.");
    }

    create!(ShareInvite {
        sender_id: current_user.id,
        sender_name,
        recipients,
        message,
    })
    .await?;

    Ok(Redirect::to("/My/InviteAFriend.aspx?Sent=1").into_response())
}
