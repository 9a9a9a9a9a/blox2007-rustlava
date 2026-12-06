use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::view::View;
use serde::Serialize;

use crate::models::{Asset, AssetType, User};

const PAGE_SIZE: u64 = 16;

#[laravel::query]
pub struct CatalogQuery {
    #[serde(alias = "m", alias = "Mode")]
    pub mode: Option<String>,
    #[serde(alias = "c", alias = "Category")]
    pub category: Option<i32>,
    #[serde(alias = "p", alias = "Page")]
    pub page: Option<u64>,
}

#[derive(Serialize)]
struct CatalogItem {
    id: i64,
    name: String,
    creator_id: i64,
    creator_name: String,
    price_robux: Option<i64>,
    price_robux_display: Option<String>,
    thumbnail_path: Option<String>,
}

pub async fn index(auth: Auth<User>, Query(params): Query<CatalogQuery>) -> laravel::Result<View> {
    let current_user = auth.user().await?;
    let category = match params.category {
        Some(2) => 2,
        _ => 8,
    };
    let asset_type = if category == 2 {
        AssetType::Tshirt
    } else {
        AssetType::Hat
    };
    let page = params.page.unwrap_or(1).max(1);
    let offset = (page - 1) * PAGE_SIZE;

    let q = Asset::query().filter(
        Asset::asset_type.eq(asset_type)
            & Asset::is_public.eq(true)
            & Asset::is_for_sale.eq(true)
            & Asset::moderation_status.ne("rejected"),
    );
    let total_count = q.clone().count().await?;
    let rows = q
        .with(Asset::creator)
        .order_by(Asset::price_robux.asc())
        .order_by(Asset::id.asc())
        .offset(offset)
        .limit(PAGE_SIZE)
        .get()
        .await?;

    let items: Vec<CatalogItem> = rows
        .into_iter()
        .map(|item| CatalogItem {
            id: item.id,
            name: item.name,
            creator_id: item.creator_id,
            creator_name: item.creator.username.clone(),
            price_robux: item.price_robux,
            price_robux_display: item.price_robux.map(format_commas),
            thumbnail_path: item.thumbnail_path,
        })
        .collect();

    let total_pages = total_count.div_ceil(PAGE_SIZE).max(1);
    let display_set = if category == 2 {
        "Shirts For Sale"
    } else {
        "Hats For Sale"
    };

    Ok(view(
        "catalog.index",
        data! {
            current_user,
            category,
            display_set,
            page,
            total_pages,
            has_prev => page > 1,
            has_next => page < total_pages,
            prev_page => page.saturating_sub(1),
            next_page => page + 1,
            items,
        },
    ))
}

fn format_commas(value: i64) -> String {
    let negative = value < 0;
    let digits = value.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + usize::from(negative));
    if negative {
        out.push('-');
    }
    let len = digits.len();
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
