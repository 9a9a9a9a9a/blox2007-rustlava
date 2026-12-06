use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::view::View;
use serde::Serialize;

use crate::models::{Asset, AssetType, User};

const PAGE_SIZE: u64 = 10;

#[laravel::query]
pub struct BrowseQuery {
    #[serde(alias = "Mode", alias = "m")]
    pub mode: Option<String>,
    #[serde(alias = "q", alias = "Search", alias = "search")]
    pub query: Option<String>,
    #[serde(alias = "p", alias = "Page")]
    pub page: Option<u64>,
    #[serde(alias = "Sort")]
    pub sort: Option<String>,
    #[serde(alias = "Dir")]
    pub dir: Option<String>,
}

#[derive(Serialize)]
struct AssetRow {
    id: i64,
    name: String,
    creator_id: i64,
    creator_name: String,
    thumbnail_path: Option<String>,
    updated_at: String,
}

#[derive(Serialize)]
struct UserRow {
    id: i64,
    username: String,
    blurb: String,
    is_online: bool,
    online_location: String,
    last_seen: String,
}

pub async fn index(auth: Auth<User>, Query(params): Query<BrowseQuery>) -> laravel::Result<View> {
    let current_user = auth.user().await?;
    let mode = normalize_mode(params.mode.as_deref());
    let search = params.query.as_deref().unwrap_or("").trim().to_owned();
    let page = params.page.unwrap_or(1).max(1);
    let offset = (page - 1) * PAGE_SIZE;

    let sort = normalize_sort(mode, params.sort.as_deref());
    let dir = normalize_dir(sort, params.dir.as_deref());
    let is_asc = dir == "asc";

    let mut users_rows = Vec::new();
    let mut asset_rows = Vec::new();
    let total_count: u64;

    if mode == "People" {
        let mut q = User::query();
        if !search.is_empty() {
            q = q.filter(User::username.contains(&search));
        }
        total_count = q.clone().count().await?;
        let ordered = match (sort, is_asc) {
            ("name", true) => q.order_by(User::username.asc()).order_by(User::id.asc()),
            ("name", false) => q.order_by(User::username.desc()).order_by(User::id.desc()),
            (_, true) => q.order_by(User::last_seen_at.asc()).order_by(User::id.asc()),
            (_, false) => q.order_by(User::last_seen_at.desc()).order_by(User::id.asc()),
        };
        let users = ordered.offset(offset).limit(PAGE_SIZE).get().await?;

        let now = laravel::now().timestamp();
        for u in users {
            let is_online = crate::presence::is_online(u.id, u.last_seen_at, now);
            let online_location = crate::presence::online_location_label(u.id, "Website");
            let last_seen = u
                .last_seen_at
                .map(|t| t.strftime("%-m/%-d/%Y %-I:%M:%S %p").to_string())
                .unwrap_or_else(|| "Never".to_owned());
            users_rows.push(UserRow {
                id: u.id,
                username: u.username,
                blurb: u.blurb,
                is_online,
                online_location,
                last_seen,
            });
        }
    } else {
        let asset_type = if mode == "Models" {
            AssetType::Model
        } else {
            AssetType::Place
        };
        let mut q = Asset::query().filter(
            Asset::asset_type.eq(asset_type)
                & Asset::is_public.eq(true)
                & Asset::moderation_status.ne("rejected"),
        );
        if !search.is_empty() {
            q = q.filter(Asset::name.contains(&search));
        }

        let assets = if sort == "creator" {
            let mut all_assets = q.with(Asset::creator).get().await?;
            total_count = all_assets.len() as u64;
            all_assets.sort_by(|a, b| {
                let cmp = a
                    .creator
                    .username
                    .to_ascii_lowercase()
                    .cmp(&b.creator.username.to_ascii_lowercase())
                    .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
                    .then_with(|| a.id.cmp(&b.id));
                if is_asc { cmp } else { cmp.reverse() }
            });
            all_assets
                .into_iter()
                .skip(offset as usize)
                .take(PAGE_SIZE as usize)
                .collect()
        } else {
            total_count = q.clone().count().await?;
            let ordered = match (sort, is_asc) {
                ("name", true) => q.order_by(Asset::name.asc()).order_by(Asset::id.asc()),
                ("name", false) => q.order_by(Asset::name.desc()).order_by(Asset::id.desc()),
                (_, true) => q.order_by(Asset::updated_at.asc()).order_by(Asset::id.asc()),
                (_, false) => q.order_by(Asset::updated_at.desc()).order_by(Asset::id.desc()),
            };
            ordered
                .with(Asset::creator)
                .offset(offset)
                .limit(PAGE_SIZE)
                .get()
                .await?
        };

        for a in assets {
            asset_rows.push(AssetRow {
                id: a.id,
                name: a.name,
                creator_id: a.creator_id,
                creator_name: a.creator.username.clone(),
                thumbnail_path: a.thumbnail_path,
                updated_at: a.updated_at.strftime("%-m/%-d/%Y %-I:%M:%S %p").to_string(),
            });
        }
    }

    let total_pages = total_count.div_ceil(PAGE_SIZE).max(1);
    let pages: Vec<u64> = (1..=total_pages.min(10)).collect();

    let next_dir_name = if sort == "name" && is_asc { "desc" } else { "asc" };
    let next_dir_creator = if sort == "creator" && is_asc { "desc" } else { "asc" };
    let next_dir_date = if sort == "date" && !is_asc { "asc" } else { "desc" };
    let next_dir_lastseen = if sort == "lastseen" && !is_asc { "asc" } else { "desc" };

    Ok(view(
        "browse.index",
        data! {
            current_user,
            mode,
            search,
            sort,
            dir,
            next_dir_name,
            next_dir_creator,
            next_dir_date,
            next_dir_lastseen,
            page,
            total_pages,
            pages,
            users => users_rows,
            assets => asset_rows,
        },
    ))
}

fn normalize_mode(raw: Option<&str>) -> &'static str {
    match raw.map(str::to_ascii_lowercase).as_deref() {
        Some("people") | Some("users") => "People",
        Some("models") => "Models",
        _ => "Places",
    }
}

fn normalize_sort(mode: &str, raw: Option<&str>) -> &'static str {
    if mode == "People" {
        match raw.map(str::to_ascii_lowercase).as_deref() {
            Some("name") => "name",
            _ => "lastseen",
        }
    } else {
        match raw.map(str::to_ascii_lowercase).as_deref() {
            Some("name") => "name",
            Some("creator") => "creator",
            _ => "date",
        }
    }
}

fn normalize_dir(sort: &str, raw: Option<&str>) -> &'static str {
    match raw.map(str::to_ascii_lowercase).as_deref() {
        Some("asc") => "asc",
        Some("desc") => "desc",
        _ => match sort {
            "name" | "creator" => "asc",
            _ => "desc",
        },
    }
}
