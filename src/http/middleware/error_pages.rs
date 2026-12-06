use axum::extract::FromRequestParts;
use http::StatusCode;
use laravel::auth::Auth;
use laravel::http::{Middleware, Next, Request, Response};

use crate::http::handlers::error::not_found_response;
use crate::models::User;

pub struct RenderForbiddenAsNotFound;

fn is_client_endpoint(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower == "/asset"
        || lower.starts_with("/asset/")
        || lower.starts_with("/data/")
        || lower.starts_with("/game/")
        || lower.starts_with("/ide/")
        || lower.starts_with("/install/")
        || lower.starts_with("/thumbs/")
}

impl Middleware for RenderForbiddenAsNotFound {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        if is_client_endpoint(request.uri().path()) {
            return Ok(next.run(request).await);
        }

        let (mut parts, body) = request.into_http().into_parts();
        let auth = Auth::<User>::from_request_parts(&mut parts, &()).await.ok();
        let request = Request::from_http(http::Request::from_parts(parts, body));

        let resp = next.run(request).await;
        if resp.status() != StatusCode::FORBIDDEN {
            return Ok(resp);
        }

        let current_user = match auth {
            Some(auth) => auth.user().await.ok().flatten(),
            None => None,
        };
        Ok(not_found_response(current_user))
    }
}
