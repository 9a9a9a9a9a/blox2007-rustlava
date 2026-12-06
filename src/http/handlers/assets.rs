use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use laravel::auth::Auth;
use laravel::http::{Request, Response};
use laravel::prelude::*;
use tokio::fs;

use crate::models::{Asset, AssetType, User};
use crate::render;
use crate::tickets;

#[laravel::query]
pub struct AssetQuery {
    #[serde(alias = "ID", alias = "AssetID", alias = "assetId")]
    pub id: Option<i64>,
    #[serde(alias = "Dep", alias = "depId")]
    pub dep: Option<i64>,
    #[serde(alias = "internal_token", alias = "InternalToken")]
    pub token: Option<String>,
    #[serde(alias = "Ticket")]
    pub ticket: Option<String>,
}

fn safe_asset_path(rel: &str) -> Option<PathBuf> {
    let mut out = PathBuf::from("storage/app/assets");
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(out)
}

fn is_roblox_xml(bytes: &[u8]) -> bool {
    let trimmed = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let trimmed = trimmed.trim_ascii_start();
    trimmed.starts_with(b"<roblox ") || trimmed.starts_with(b"<roblox>")
}

fn detect_content_type(bytes: &[u8], fallback: &'static str) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        "image/jpeg"
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        "image/gif"
    } else if bytes.starts_with(b"RIFF") {
        "audio/wav"
    } else if bytes.starts_with(b"version 1.") {
        "text/plain"
    } else if is_roblox_xml(bytes) {
        "application/xml"
    } else {
        fallback
    }
}

fn extract_roblox_asset_id(url: &str) -> Option<u64> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();

    if let Some(rest) = lower.strip_prefix("rbxassetid://") {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        return digits.parse().ok();
    }

    if !lower.contains("roblox.com/asset") && !lower.contains("roblox.com/data/get.ashx") {
        return None;
    }

    let query = trimmed.split_once('?')?.1;
    for part in query.replace("&amp;", "&").split('&') {
        if let Some((k, v)) = part.split_once('=')
            && k.eq_ignore_ascii_case("id")
        {
            let digits: String = v.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(id) = digits.parse() {
                return Some(id);
            }
        }
    }

    None
}

fn rewrite_xml_asset_urls(bytes: Vec<u8>, app_url: &str) -> Vec<u8> {
    if !is_roblox_xml(&bytes) {
        return bytes;
    }

    let text = String::from_utf8(bytes)
        .unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned());

    let base = app_url.trim_end_matches('/');
    let mut out = String::with_capacity(text.len() + 256);
    let mut rest = text.as_str();

    while let Some(open_idx) = rest.find("<url>") {
        let after_open = open_idx + "<url>".len();
        out.push_str(&rest[..after_open]);
        rest = &rest[after_open..];

        if let Some(close_idx) = rest.find("</url>") {
            let inner = &rest[..close_idx];
            if let Some(dep_id) = extract_roblox_asset_id(inner) {
                out.push_str(base);
                out.push_str("/Asset/?dep=");
                out.push_str(&dep_id.to_string());
            } else {
                out.push_str(inner);
            }
            out.push_str("</url>");
            rest = &rest[close_idx + "</url>".len()..];
        } else {
            break;
        }
    }

    out.push_str(rest);
    out.into_bytes()
}

fn can_download_asset(
    asset: &Asset,
    current_user_id: Option<i64>,
    is_internal: bool,
) -> bool {
    if is_internal {
        return true;
    }

    if let Some(uid) = current_user_id
        && uid == asset.creator_id
    {
        return true;
    }

    match asset.asset_type {
        AssetType::Place => asset.is_public && asset.allow_copying,
        AssetType::Model => asset.is_public,
        _ => asset.is_public,
    }
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .expect("assetdelivery reqwest client")
    })
}

fn roblox_cookie_header() -> Option<String> {
    let raw = std::env::var("ROBLOX_COOKIE").ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with(".ROBLOSECURITY=") {
        Some(trimmed.to_owned())
    } else {
        Some(format!(".ROBLOSECURITY={trimmed}"))
    }
}

const ASSETDELIVERY_WINDOW: Duration = Duration::from_secs(30);
const ASSETDELIVERY_MAX_REQUESTS_PER_IP: usize = 50;
const ASSETDELIVERY_NEGATIVE_TTL: Duration = Duration::from_secs(300);
const ASSETDELIVERY_BACKOFF: Duration = Duration::from_secs(60);

#[derive(Default)]
struct FallbackLimiter {
    per_ip_requests: HashMap<IpAddr, VecDeque<Instant>>,
    backoff_until: Option<Instant>,
    negative_cache: HashMap<i64, Instant>,
}

impl FallbackLimiter {
    fn try_acquire(&mut self, ip: IpAddr, asset_id: i64, now: Instant) -> bool {
        if self.backoff_until.is_some_and(|until| now < until) {
            return false;
        }
        self.negative_cache.retain(|_, expires| *expires > now);
        if self.negative_cache.contains_key(&asset_id) {
            return false;
        }

        self.per_ip_requests.retain(|_, queue| {
            while queue
                .front()
                .is_some_and(|t| now.duration_since(*t) >= ASSETDELIVERY_WINDOW)
            {
                queue.pop_front();
            }
            !queue.is_empty()
        });

        let queue = self.per_ip_requests.entry(ip).or_default();
        if queue.len() >= ASSETDELIVERY_MAX_REQUESTS_PER_IP {
            return false;
        }
        queue.push_back(now);
        true
    }

    fn record_failure(&mut self, asset_id: i64, is_rate_limited: bool, now: Instant) {
        if is_rate_limited {
            self.backoff_until = Some(now + ASSETDELIVERY_BACKOFF);
        } else {
            self.negative_cache
                .insert(asset_id, now + ASSETDELIVERY_NEGATIVE_TTL);
        }
    }
}

fn fallback_limiter() -> &'static Mutex<FallbackLimiter> {
    static LIMITER: OnceLock<Mutex<FallbackLimiter>> = OnceLock::new();
    LIMITER.get_or_init(|| Mutex::new(FallbackLimiter::default()))
}

async fn fetch_from_assetdelivery(ip: IpAddr, asset_id: i64) -> Option<Vec<u8>> {
    let cookie = roblox_cookie_header()?;
    {
        let mut limiter = fallback_limiter().lock().ok()?;
        if !limiter.try_acquire(ip, asset_id, Instant::now()) {
            return None;
        }
    }

    let url = format!("https://assetdelivery.roblox.com/v1/asset?id={asset_id}");
    let resp = match http_client()
        .get(&url)
        .header(reqwest::header::COOKIE, cookie)
        .send()
        .await
    {
        Ok(resp) => resp,
        Err(_) => {
            if let Ok(mut limiter) = fallback_limiter().lock() {
                limiter.record_failure(asset_id, false, Instant::now());
            }
            return None;
        }
    };

    if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        if let Ok(mut limiter) = fallback_limiter().lock() {
            limiter.record_failure(asset_id, true, Instant::now());
        }
        return None;
    }

    if !resp.status().is_success() {
        if let Ok(mut limiter) = fallback_limiter().lock() {
            limiter.record_failure(asset_id, false, Instant::now());
        }
        return None;
    }

    let bytes = resp.bytes().await.ok()?;
    if bytes.is_empty() {
        if let Ok(mut limiter) = fallback_limiter().lock() {
            limiter.record_failure(asset_id, false, Instant::now());
        }
        return None;
    }
    Some(bytes.to_vec())
}

async fn serve_dep(dep_id: i64, app_url: &str, client_ip: IpAddr) -> laravel::Result<Response> {
    if dep_id <= 0 {
        return Err(laravel::abort(404));
    }

    let dep_path = PathBuf::from("storage/app/assets/deps").join(dep_id.to_string());
    let cache_path = PathBuf::from("storage/app/cache/assets").join(dep_id.to_string());

    let bytes = if let Ok(bytes) = fs::read(&dep_path).await {
        bytes
    } else if let Ok(bytes) = fs::read(&cache_path).await {
        bytes
    } else if let Some(bytes) = fetch_from_assetdelivery(client_ip, dep_id).await {
        if let Some(parent) = cache_path.parent() {
            let _ = fs::create_dir_all(parent).await;
        }
        let _ = fs::write(&cache_path, &bytes).await;
        bytes
    } else {
        return Err(laravel::abort(404));
    };

    let content_type = detect_content_type(&bytes, "application/octet-stream");
    let body = if content_type == "application/xml" {
        rewrite_xml_asset_urls(bytes, app_url)
    } else {
        bytes
    };

    Ok(Response::new(body).with_header("content-type", content_type))
}

pub async fn show(
    auth: Auth<User>,
    Query(query): Query<AssetQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let app_url = laravel::config().app.url.trim_end_matches('/').to_owned();
    let client_ip = request.ip();

    if let Some(dep_id) = query.dep {
        return serve_dep(dep_id, &app_url, client_ip).await;
    }

    let Some(asset_id) = query.id else {
        return Err(laravel::abort(404));
    };

    let is_internal = query.token.as_deref().is_some_and(|t| {
        tickets::constant_time_eq(t, render::internal_asset_token())
            || tickets::constant_time_eq(t, tickets::gameserver_secret())
    });

    if let Some(asset) = Asset::find(asset_id).await? {
        let ticket_user_id = query
            .ticket
            .as_deref()
            .and_then(|t| tickets::authorized_asset_user(t, asset.id));
        let authorized_user_id = if is_internal {
            None
        } else if ticket_user_id.is_some() {
            ticket_user_id
        } else {
            auth.user().await?.map(|u| u.id)
        };

        if !can_download_asset(&asset, authorized_user_id, is_internal) {
            return Err(laravel::abort(403));
        }

        let Some(storage_rel) = asset.storage_path.as_deref() else {
            return Err(laravel::abort(404));
        };
        let Some(path) = safe_asset_path(storage_rel) else {
            return Err(laravel::abort(404));
        };
        let Ok(bytes) = fs::read(&path).await else {
            return Err(laravel::abort(404));
        };

        let fallback = match asset.asset_type {
            AssetType::Tshirt | AssetType::Decal => match path.extension().and_then(|e| e.to_str()) {
                Some("jpg" | "jpeg") => "image/jpeg",
                Some("gif") => "image/gif",
                _ => "image/png",
            },
            AssetType::Audio => "audio/wav",
            _ => "application/xml",
        };
        let content_type = detect_content_type(&bytes, fallback);
        let body = if content_type == "application/xml" {
            rewrite_xml_asset_urls(bytes, &app_url)
        } else {
            bytes
        };
        return Ok(Response::new(body).with_header("content-type", content_type));
    }

    serve_dep(asset_id, &app_url, client_ip).await
}
