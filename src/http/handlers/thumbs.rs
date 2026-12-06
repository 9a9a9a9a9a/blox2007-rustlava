use std::path::Path;
use std::time::UNIX_EPOCH;

use http::{HeaderMap, StatusCode};
use laravel::http::Response;
use laravel::prelude::*;
use tokio::fs;

use crate::models::{Asset, AssetType, User, UserAsset};
use crate::render::{self, BodyColors};

#[laravel::query]
pub struct AvatarThumbQuery {
    #[serde(alias = "userId", alias = "UserID", alias = "userid", alias = "ID", alias = "id")]
    pub user_id: Option<i64>,
    #[serde(alias = "UserName", alias = "username")]
    pub username: Option<String>,
    #[serde(alias = "width", alias = "Width", alias = "X")]
    pub x: Option<u32>,
    #[serde(alias = "height", alias = "Height", alias = "Y")]
    pub y: Option<u32>,
}

#[laravel::query]
pub struct AssetThumbQuery {
    #[serde(alias = "assetId", alias = "AssetID", alias = "assetid", alias = "ID", alias = "id")]
    pub asset_id: Option<i64>,
    #[serde(alias = "width", alias = "Width", alias = "X")]
    pub x: Option<u32>,
    #[serde(alias = "height", alias = "Height", alias = "Y")]
    pub y: Option<u32>,
}

fn metadata_etag(meta: &std::fs::Metadata) -> String {
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("\"{mtime:x}-{:x}\"", meta.len())
}

fn bytes_etag(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("\"{hash:016x}-{}\"", bytes.len())
}

fn if_none_match_hit(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get(http::header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == etag)
}

async fn try_serve_cached(
    path: &Path,
    headers: &HeaderMap,
    cache_control: &'static str,
) -> Option<Response> {
    let meta = fs::metadata(path).await.ok()?;
    let etag = metadata_etag(&meta);
    if if_none_match_hit(headers, &etag) {
        return Some(
            Response::new(Vec::<u8>::new())
                .with_status(StatusCode::NOT_MODIFIED)
                .with_header("etag", etag)
                .with_header("cache-control", cache_control),
        );
    }
    let bytes = fs::read(path).await.ok()?;
    Some(
        Response::new(bytes)
            .with_header("content-type", "image/png")
            .with_header("etag", etag)
            .with_header("cache-control", cache_control),
    )
}

async fn png_response(
    cache_path: &Path,
    bytes: Vec<u8>,
    headers: &HeaderMap,
    cache_control: &'static str,
) -> Response {
    let etag = match fs::metadata(cache_path).await {
        Ok(meta) => metadata_etag(&meta),
        Err(_) => bytes_etag(&bytes),
    };
    if if_none_match_hit(headers, &etag) {
        return Response::new(Vec::<u8>::new())
            .with_status(StatusCode::NOT_MODIFIED)
            .with_header("etag", etag)
            .with_header("cache-control", cache_control);
    }

    Response::new(bytes)
        .with_header("content-type", "image/png")
        .with_header("etag", etag)
        .with_header("cache-control", cache_control)
}

async fn unavail_response(filename: &str) -> laravel::Result<Response> {
    let path = laravel::config().app.public_path(format!("images/{filename}"));
    let bytes = fs::read(path).await?;
    Ok(Response::new(bytes)
        .with_header("content-type", "image/png")
        .with_header("cache-control", "no-store"))
}

pub async fn avatar(
    headers: HeaderMap,
    Query(query): Query<AvatarThumbQuery>,
) -> laravel::Result<Response> {
    let user_id = if let Some(id) = query.user_id {
        id
    } else if let Some(raw_name) = query.username.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let found = match User::query().filter(User::username.eq(raw_name)).first().await? {
            Some(user) => Some(user),
            None => User::query()
                .get()
                .await?
                .into_iter()
                .find(|u| u.username.eq_ignore_ascii_case(raw_name)),
        };
        let Some(user) = found else {
            return unavail_response("unavail-150x200.png").await;
        };
        user.id
    } else {
        return unavail_response("unavail-150x200.png").await;
    };

    let width = query.x.unwrap_or(150).clamp(32, 512);
    let height = query.y.unwrap_or(200).clamp(32, 512);
    let cache_path = render::avatar_cache_path(user_id, width, height);

    if let Some(resp) = try_serve_cached(&cache_path, &headers, "no-cache, must-revalidate").await {
        return Ok(resp);
    }

    let Some(user) = User::find(user_id).await? else {
        return unavail_response("unavail-150x200.png").await;
    };

    let colors = BodyColors::from_json_str(&user.body_colors_json);

    let equipped = UserAsset::query()
        .filter(UserAsset::user_id.eq(user.id) & UserAsset::is_equipped.eq(true))
        .with(UserAsset::asset)
        .get()
        .await?;

    let app_url = laravel::config().app.url.trim_end_matches('/').to_owned();
    let token = render::internal_asset_token();
    let mut appearance_urls = Vec::new();
    let mut shirt_url: Option<String> = None;

    for ua in equipped {
        if ua.asset.storage_path.is_none() {
            continue;
        }
        let url = format!("{app_url}/Asset/?id={}&token={token}", ua.asset_id);
        if ua.asset.asset_type == AssetType::Tshirt {
            if shirt_url.is_none() {
                shirt_url = Some(url);
            }
        } else {
            appearance_urls.push(url);
        }
    }

    match render::render_avatar(user.id, colors, &appearance_urls, shirt_url.as_deref(), width, height).await {
        Ok(png) => Ok(png_response(&cache_path, png, &headers, "no-cache, must-revalidate").await),
        Err(err) => {
            tracing::warn!(user_id = user.id, %err, "avatar render failed, serving fallback");
            unavail_response("unavail-150x200.png").await
        }
    }
}

pub async fn asset(
    headers: HeaderMap,
    Query(query): Query<AssetThumbQuery>,
) -> laravel::Result<Response> {
    let Some(asset_id) = query.asset_id else {
        return unavail_response("unavail-110x110.png").await;
    };

    let Some(asset) = Asset::find(asset_id).await? else {
        return unavail_response("unavail-110x110.png").await;
    };

    let (default_w, default_h, fallback) = match asset.asset_type {
        AssetType::Place => (420, 230, "unavail-420x230.png"),
        _ => (110, 110, "unavail-110x110.png"),
    };
    let width = query.x.unwrap_or(default_w).clamp(32, 512);
    let height = query.y.unwrap_or(default_h).clamp(32, 512);

    if asset.moderation_status == "rejected" {
        let unapproved = if width > 150 || height > 150 {
            "Unapproved-250x250.png"
        } else {
            "Unapproved-120x120.png"
        };
        return unavail_response(unapproved).await;
    }

    let cache_path = render::asset_cache_path(asset.id, width, height);
    if let Some(resp) = try_serve_cached(&cache_path, &headers, "no-cache, must-revalidate").await {
        return Ok(resp);
    }

    let app_url = laravel::config().app.url.trim_end_matches('/').to_owned();

    match render::render_asset(&asset, &app_url, width, height).await {
        Ok(Some(png)) => Ok(png_response(&cache_path, png, &headers, "no-cache, must-revalidate").await),
        Ok(None) => unavail_response(fallback).await,
        Err(err) => {
            tracing::warn!(asset_id = asset.id, %err, "asset render failed, serving fallback");
            unavail_response(fallback).await
        }
    }
}
