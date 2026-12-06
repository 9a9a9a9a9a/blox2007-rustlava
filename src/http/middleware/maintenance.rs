use axum::extract::FromRequestParts;
use http::StatusCode;
use laravel::auth::Auth;
use laravel::http::{IntoResponse, Middleware, Next, Redirect, Request, Response};
use laravel::prelude::*;

use crate::maintenance;
use crate::models::User;
use crate::render;
use crate::tickets;

const BYPASS_COOKIE: &str = "roblox_maintenance_bypass";

pub struct CheckMaintenanceMode;

fn is_allowed_during_maintenance(path: &str, query: Option<&str>) -> bool {
    let lower = path.to_ascii_lowercase();
    if lower == "/login"
        || lower == "/login/"
        || lower == "/login/default.aspx"
        || lower == "/login/logout.aspx"
        || lower == "/maintenance"
        || lower == "/maintenance.aspx"
        || lower == "/roblox.ico"
        || lower == "/favicon.ico"
        || lower == "/up"
        || lower == "/asset/bodycolors.ashx"
        || lower == "/asset/shirtgraphic.ashx"
        || lower.starts_with("/images/")
        || lower.starts_with("/css/")
    {
        return true;
    }

    if (lower == "/asset" || lower == "/asset/" || lower == "/data/get.ashx")
        && let Some(q) = query
    {
        let render_tok = render::internal_asset_token();
        let gs_tok = tickets::gameserver_secret();
        for part in q.split('&') {
            if let Some((k, v)) = part.split_once('=')
                && (((k.eq_ignore_ascii_case("token") || k.eq_ignore_ascii_case("internal_token"))
                    && (tickets::constant_time_eq(v, render_tok)
                        || tickets::constant_time_eq(v, gs_tok)))
                    || (k.eq_ignore_ascii_case("dep") && !v.is_empty()))
            {
                return true;
            }
        }
    }

    if (lower == "/game/gameserver.ashx" || lower == "/game/statistics.ashx")
        && let Some(q) = query
    {
        let gs_tok = tickets::gameserver_secret();
        for part in q.split('&') {
            if let Some((k, v)) = part.split_once('=')
                && k.eq_ignore_ascii_case("key")
                && tickets::constant_time_eq(v, gs_tok)
            {
                return true;
            }
        }
    }

    false
}

fn extract_key_and_clean_query(query: &str) -> (Option<String>, String) {
    let mut found_key = None;
    let mut kept = Vec::new();
    for part in query.split('&') {
        if part.is_empty() {
            continue;
        }
        if let Some((k, v)) = part.split_once('=')
            && k.eq_ignore_ascii_case("key")
            && found_key.is_none()
        {
            found_key = Some(v.to_owned());
            continue;
        }
        kept.push(part);
    }
    (found_key, kept.join("&"))
}

pub fn maintenance_response() -> Response {
    let mut resp = view("maintenance", data! {}).into_response();
    *resp.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
    resp.with_header("retry-after", "30")
}

impl Middleware for CheckMaintenanceMode {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        if !maintenance::is_enabled() {
            return Ok(next.run(request).await);
        }

        if let Some(query) = request.uri().query() {
            let (maybe_key, remaining) = extract_key_and_clean_query(query);
            if let Some(candidate) = maybe_key
                && maintenance::key_matches(&candidate)
            {
                let raw_path = request.uri().path();
                let lower_path = raw_path.to_ascii_lowercase();
                let safe_path = if lower_path == "/maintenance"
                    || lower_path == "/maintenance.aspx"
                    || !raw_path.starts_with('/')
                    || raw_path.starts_with("//")
                    || raw_path.starts_with("/\\")
                {
                    "/"
                } else {
                    raw_path
                };
                let clean_target = if remaining.is_empty() {
                    safe_path.to_owned()
                } else {
                    format!("{safe_path}?{remaining}")
                };
                let cookie = format!("{BYPASS_COOKIE}={candidate}; Path=/; HttpOnly; SameSite=Lax");
                return Ok(Redirect::to(clean_target)
                    .into_response()
                    .with_header("set-cookie", cookie));
            }
        }

        if is_allowed_during_maintenance(request.uri().path(), request.uri().query()) {
            return Ok(next.run(request).await);
        }

        if request
            .cookie(BYPASS_COOKIE)
            .as_deref()
            .is_some_and(maintenance::key_matches)
        {
            return Ok(next.run(request).await);
        }

        let (mut parts, body) = request.into_http().into_parts();
        let is_admin = match Auth::<User>::from_request_parts(&mut parts, &()).await {
            Ok(auth) => auth.user().await.ok().flatten().is_some_and(|u| u.is_admin),
            Err(_) => false,
        };
        let request = Request::from_http(http::Request::from_parts(parts, body));

        if is_admin {
            return Ok(next.run(request).await);
        }

        Ok(maintenance_response())
    }
}
