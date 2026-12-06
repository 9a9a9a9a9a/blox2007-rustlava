use std::io::Read;
use std::path::{Component, Path, PathBuf};

use axum::body::Bytes;
use flate2::read::GzDecoder;
use http::StatusCode;
use laravel::auth::Auth;
use laravel::http::Response;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Serialize;
use tokio::fs;
use uuid::Uuid;

use crate::models::{Asset, AssetType, User};
use crate::render;
use crate::tickets::{self, TicketPurpose};

const MAX_UPLOAD_BYTES: usize = 32 * 1024 * 1024;
const TOOLBOX_PER_PAGE: u64 = 20;

#[laravel::query]
pub struct UploadQuery {
    #[serde(alias = "assetId", alias = "AssetID", alias = "id", alias = "ID")]
    pub assetid: Option<i64>,
    #[serde(alias = "Ticket")]
    pub ticket: Option<String>,
    #[serde(alias = "Type")]
    pub r#type: Option<String>,
    #[serde(alias = "Name")]
    pub name: Option<String>,
    #[serde(alias = "Description")]
    pub description: Option<String>,
    #[serde(alias = "IsPublic")]
    pub ispublic: Option<String>,
}

#[laravel::query]
pub struct ToolboxQuery {
    #[serde(alias = "Category")]
    pub category: Option<String>,
    #[serde(alias = "Query")]
    pub query: Option<String>,
    #[serde(alias = "PageIndex")]
    pub page_index: Option<u64>,
}

#[derive(Serialize)]
struct ToolboxItem {
    id: i64,
    name: String,
}

fn safe_storage_path(rel: &str) -> Option<PathBuf> {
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

fn decode_upload_bytes(raw: &[u8]) -> Result<Vec<u8>, &'static str> {
    if raw.is_empty() || raw.len() > MAX_UPLOAD_BYTES {
        return Err("Invalid payload size");
    }

    let decoded = if raw.len() >= 2 && raw[0] == 0x1f && raw[1] == 0x8b {
        let mut decoder = GzDecoder::new(raw).take((MAX_UPLOAD_BYTES + 1) as u64);
        let mut out = Vec::new();
        decoder
            .read_to_end(&mut out)
            .map_err(|_| "Invalid gzip stream")?;
        if out.len() > MAX_UPLOAD_BYTES {
            return Err("Decompressed payload exceeds limit");
        }
        out
    } else {
        raw.to_vec()
    };

    if !is_roblox_xml(&decoded) {
        return Err("Payload is not valid ROBLOX XML");
    }

    Ok(decoded)
}

async fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).await?;
    }
    let tmp = path.with_extension(format!("tmp.{}", Uuid::new_v4()));
    fs::write(&tmp, bytes).await?;
    fs::rename(&tmp, path).await
}

pub async fn start() -> Redirect {
    Redirect::to("/Games.aspx")
}

pub async fn play_start() -> Redirect {
    Redirect::to("/")
}

pub async fn show_upload() -> laravel::Result<laravel::view::View> {
    Ok(view("ide.upload", data! {}))
}

pub async fn show_save_model(auth: Auth<User>) -> laravel::Result<laravel::view::View> {
    let current_user = auth.user().await?;
    Ok(view("ide.save_model", data! { current_user }))
}

pub async fn upload_data(
    auth: Auth<User>,
    Query(query): Query<UploadQuery>,
    body: Bytes,
) -> laravel::Result<Response> {
    let payload = match decode_upload_bytes(&body) {
        Ok(bytes) => bytes,
        Err(msg) => {
            return Ok(Response::new(msg)
                .with_status(StatusCode::BAD_REQUEST)
                .with_header("content-type", "text/plain"));
        }
    };

    let target_asset_id = query.assetid.filter(|&id| id > 0);

    let uploader_id = if let Some(tok) = query.ticket.as_deref()
        && let Some(ticket) = tickets::peek(tok, TicketPurpose::Upload)
    {
        if let Some(aid) = target_asset_id
            && ticket.asset_id != aid
        {
            return Err(laravel::abort(403));
        }
        Some(ticket.user_id)
    } else {
        auth.user().await?.map(|u| u.id)
    };

    let Some(user_id) = uploader_id else {
        return Err(laravel::abort(403));
    };

    if let Some(asset_id) = target_asset_id {
        let Some(mut asset) = Asset::find(asset_id).await? else {
            return Err(laravel::abort(404));
        };
        if asset.creator_id != user_id {
            return Err(laravel::abort(403));
        }

        let rel_path = asset.storage_path.clone().unwrap_or_else(|| match asset.asset_type {
            AssetType::Place => format!("places/{}.rbxl", asset.id),
            _ => format!("models/{}.rbxm", asset.id),
        });

        let Some(disk_path) = safe_storage_path(&rel_path) else {
            return Err(laravel::abort(400));
        };

        write_atomic(&disk_path, &payload).await?;

        update!(asset {
            storage_path: Some(rel_path),
        })
        .await?;

        render::invalidate_asset(asset.id).await;
        return Ok(Response::new(asset.id.to_string()).with_header("content-type", "text/plain"));
    }

    let is_model = query
        .r#type
        .as_deref()
        .is_none_or(|t| t.eq_ignore_ascii_case("model"));
    if !is_model {
        return Err(laravel::abort(400));
    }

    let name = query
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("My Model")
        .chars()
        .take(100)
        .collect::<String>();
    let description = query
        .description
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .chars()
        .take(1000)
        .collect::<String>();
    let is_public = query
        .ispublic
        .as_deref()
        .is_none_or(|v| v.eq_ignore_ascii_case("true") || v == "1" || v.eq_ignore_ascii_case("on"));

    let mut asset = create!(Asset {
        creator_id: user_id,
        asset_type: AssetType::Model,
        name,
        description,
        is_public,
        allow_copying: true,
        storage_path: None::<String>,
    })
    .await?;

    let rel_path = format!("models/{}.rbxm", asset.id);
    let Some(disk_path) = safe_storage_path(&rel_path) else {
        return Err(laravel::abort(500));
    };
    write_atomic(&disk_path, &payload).await?;

    update!(asset {
        storage_path: Some(rel_path),
    })
    .await?;

    render::invalidate_asset(asset.id).await;
    Ok(Response::new(asset.id.to_string()).with_header("content-type", "text/plain"))
}

pub async fn client_toolbox(
    auth: Auth<User>,
    Query(query): Query<ToolboxQuery>,
) -> laravel::Result<laravel::view::View> {
    let current_user = auth.user().await?;
    let category = query
        .category
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("AllModels")
        .to_owned();
    let search = query.query.as_deref().map(str::trim).unwrap_or("").to_owned();
    let page = query.page_index.unwrap_or(1).max(1);

    let all_models = if category.eq_ignore_ascii_case("MyModels") {
        if let Some(user) = &current_user {
            Asset::query()
                .filter(Asset::asset_type.eq(AssetType::Model) & Asset::creator_id.eq(user.id))
                .order_by(Asset::updated_at.desc())
                .order_by(Asset::id.desc())
                .get()
                .await?
        } else {
            Vec::new()
        }
    } else {
        Asset::query()
            .filter(Asset::asset_type.eq(AssetType::Model) & Asset::is_public.eq(true))
            .order_by(Asset::id.asc())
            .get()
            .await?
    };

    let search_lower = search.to_ascii_lowercase();
    let filtered: Vec<Asset> = all_models
        .into_iter()
        .filter(|m| {
            let name_lower = m.name.to_ascii_lowercase();
            let desc_lower = m.description.to_ascii_lowercase();
            let cat_ok = match category.as_str() {
                "15" => name_lower.contains("billboard"),
                "16" => name_lower.contains("spawn") || name_lower.contains("leaderboard"),
                _ => true,
            };
            let search_ok = search_lower.is_empty()
                || name_lower.contains(&search_lower)
                || desc_lower.contains(&search_lower);
            cat_ok && search_ok
        })
        .collect();

    let total = filtered.len() as u64;
    let total_pages = total.div_ceil(TOOLBOX_PER_PAGE).max(1);
    let page = page.min(total_pages);
    let start = ((page - 1) * TOOLBOX_PER_PAGE) as usize;
    let end = (start + TOOLBOX_PER_PAGE as usize).min(filtered.len());

    let items: Vec<ToolboxItem> = filtered[start..end]
        .iter()
        .map(|m| ToolboxItem {
            id: m.id,
            name: m.name.clone(),
        })
        .collect();

    let range_start = if total == 0 { 0 } else { start as u64 + 1 };
    let range_end = end as u64;
    let has_prev = page > 1;
    let has_next = page < total_pages;

    Ok(view(
        "ide.toolbox",
        data! {
            category,
            search,
            page,
            total,
            range_start,
            range_end,
            has_prev,
            has_next,
            items,
        },
    ))
}
