use http::StatusCode;
use laravel::auth::Auth;
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use laravel::view::View;

use crate::models::User;

pub async fn default(auth: Auth<User>) -> laravel::Result<View> {
    let current_user = auth.user().await?;
    Ok(view("error.default", data! { current_user }))
}

pub async fn doesnt_exist(auth: Auth<User>) -> laravel::Result<View> {
    let current_user = auth.user().await?;
    Ok(view("error.doesnt_exist", data! { current_user }))
}

pub fn not_found_response(current_user: Option<User>) -> Response {
    let mut resp = view("error.doesnt_exist", data! { current_user }).into_response();
    *resp.status_mut() = StatusCode::NOT_FOUND;
    resp
}

pub async fn not_found(auth: Auth<User>) -> laravel::Result<Response> {
    let current_user = auth.user().await?;
    Ok(not_found_response(current_user))
}

pub async fn unsafe_input() -> laravel::Result<View> {
    Ok(view("error.unsafe_input", data! {}))
}
