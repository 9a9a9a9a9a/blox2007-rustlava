use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::view::View;

use crate::models::User;

#[laravel::query]
pub struct HelpQuery {
    pub answer: Option<String>,
}

pub async fn about(auth: Auth<User>) -> laravel::Result<View> {
    let current_user = auth.user().await?;
    Ok(view("info.about", data! { current_user }))
}

pub async fn terms(auth: Auth<User>) -> laravel::Result<View> {
    let current_user = auth.user().await?;
    Ok(view("info.terms_of_service", data! { current_user }))
}

pub async fn privacy(auth: Auth<User>) -> laravel::Result<View> {
    let current_user = auth.user().await?;
    Ok(view("info.privacy", data! { current_user }))
}

pub async fn jobs(auth: Auth<User>) -> laravel::Result<View> {
    let current_user = auth.user().await?;
    Ok(view("info.jobs", data! { current_user }))
}

pub async fn contact(auth: Auth<User>) -> laravel::Result<View> {
    let current_user = auth.user().await?;
    Ok(view("info.contact_us", data! { current_user }))
}

pub async fn parents(auth: Auth<User>) -> laravel::Result<View> {
    let current_user = auth.user().await?;
    Ok(view("info.parents", data! { current_user }))
}

pub async fn blog(auth: Auth<User>) -> laravel::Result<View> {
    let current_user = auth.user().await?;
    Ok(view("info.blog", data! { current_user }))
}

pub async fn help(auth: Auth<User>, Query(query): Query<HelpQuery>) -> laravel::Result<View> {
    let current_user = auth.user().await?;
    let feedback = query.answer.as_deref().map(|a| a.to_ascii_lowercase());
    Ok(view("info.help", data! { current_user, feedback }))
}

pub async fn eula() -> laravel::Result<View> {
    Ok(view("info.eula", data! {}))
}
