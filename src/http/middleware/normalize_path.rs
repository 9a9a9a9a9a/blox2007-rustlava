use std::task::{Context, Poll};

use axum::extract::Request;
use http::Uri;
use tower::{Layer, Service};

#[derive(Clone, Copy, Debug, Default)]
pub struct NormalizeWebFormsPathLayer;

impl<S> Layer<S> for NormalizeWebFormsPathLayer {
    type Service = NormalizeWebFormsPath<S>;

    fn layer(&self, inner: S) -> Self::Service {
        NormalizeWebFormsPath { inner }
    }
}

#[derive(Clone, Debug)]
pub struct NormalizeWebFormsPath<S> {
    inner: S,
}

impl<S> Service<Request> for NormalizeWebFormsPath<S>
where
    S: Service<Request>,
{
    type Response = S::Response;
    type Error = S::Error;
    type Future = S::Future;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, mut request: Request) -> Self::Future {
        let uri = request.uri();
        if should_lowercase_path(uri.path()) {
            let lowered_path = uri.path().to_ascii_lowercase();
            let path_and_query = match uri.query() {
                Some(query) => format!("{lowered_path}?{query}"),
                None => lowered_path,
            };

            let mut parts = uri.clone().into_parts();
            if let Ok(parsed) = path_and_query.parse() {
                parts.path_and_query = Some(parsed);
                if let Ok(new_uri) = Uri::from_parts(parts) {
                    *request.uri_mut() = new_uri;
                }
            }
        }

        self.inner.call(request)
    }
}

fn should_lowercase_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".aspx")
        || lower.ends_with(".ashx")
        || lower.ends_with(".htm")
        || lower == "/login"
        || lower == "/login/"
        || lower == "/admin"
        || lower == "/admin/"
        || lower == "/admin/moderation"
        || lower == "/admin/moderation/"
        || lower == "/forum"
        || lower == "/forum/"
        || lower == "/forum/moderate"
        || lower == "/forum/moderate/"
        || lower == "/forum/search"
        || lower == "/forum/search/"
        || lower == "/forum/msgs"
        || lower == "/forum/msgs/"
        || lower == "/maintenance"
        || lower == "/maintenance/"
        || lower == "/asset"
        || lower == "/asset/"
        || lower == "/install"
        || lower.starts_with("/install/")
        || lower == "/uri/uri.xml"
        || lower == "/uri.xml"
        || lower == "/css/roblox.css"
        || lower == "/favicon.ico"
}
