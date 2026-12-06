use axum::extract::FromRequestParts;
use laravel::auth::Auth;
use laravel::http::{IntoResponse, Middleware, Next, Redirect, Request, Response};

use crate::http::handlers::membership;
use crate::models::User;

pub struct CheckUserModeration;

fn is_allowed_while_moderated(path: &str, query: Option<&str>) -> bool {
    let lower = path.to_ascii_lowercase();
    if lower == "/membership/notapproved.aspx"
        || lower == "/login/logout.aspx"
        || lower == "/info/termsofservice.aspx"
        || lower == "/info/privacy.aspx"
        || lower == "/info/about.aspx"
        || lower == "/info/contactus.aspx"
        || lower == "/info/jobs.aspx"
        || lower == "/maintenance"
        || lower == "/maintenance.aspx"
        || lower == "/roblox.ico"
        || lower == "/favicon.ico"
        || lower == "/up"
        || lower.starts_with("/css/")
        || lower.starts_with("/images/")
        || lower.starts_with("/js/")
        || lower.starts_with("/thumbs/")
        || lower.starts_with("/error/")
        || lower == "/asset"
        || lower == "/asset/"
        || lower == "/asset/bodycolors.ashx"
        || lower == "/asset/shirtgraphic.ashx"
        || lower == "/data/get.ashx"
        || lower == "/game/gameserver.ashx"
        || lower == "/game/statistics.ashx"
    {
        return true;
    }

    if (lower == "/login" || lower == "/login/" || lower == "/login/default.aspx")
        && let Some(q) = query
    {
        for part in q.split('&') {
            if let Some((k, v)) = part.split_once('=')
                && k.eq_ignore_ascii_case("logout")
                && (v == "1" || v.eq_ignore_ascii_case("true"))
            {
                return true;
            }
        }
    }

    false
}

impl Middleware for CheckUserModeration {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        if is_allowed_while_moderated(request.uri().path(), request.uri().query()) {
            return Ok(next.run(request).await);
        }

        let (mut parts, body) = request.into_http().into_parts();
        let current_user = match Auth::<User>::from_request_parts(&mut parts, &()).await {
            Ok(auth) => auth.user().await.ok().flatten(),
            Err(_) => None,
        };
        let request = Request::from_http(http::Request::from_parts(parts, body));

        if let Some(user) = current_user
            && !user.is_admin
            && let Some(action) = membership::active_moderation_for_user(user.id)
                .await
                .ok()
                .flatten()
        {
            return Ok(Redirect::to(format!(
                "/Membership/NotApproved.aspx?id={}",
                action.id
            ))
            .into_response());
        }

        Ok(next.run(request).await)
    }
}
