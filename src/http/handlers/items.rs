use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use laravel::auth::Auth;
use laravel::http::{IntoResponse, Redirect, Response};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;
use tokio::sync::Mutex;

use crate::economy;
use crate::http::handlers::games::relative_time;
use crate::models::{Asset, AssetType, StatEventType, User, UserAsset};
use crate::render;

async fn purchase_lock(user_id: i64) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<i64, Arc<Mutex<()>>>>> = OnceLock::new();
    let map = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().await;
    guard
        .entry(user_id)
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

#[laravel::query]
pub struct ItemQuery {
    #[serde(alias = "ID", alias = "ItemID", alias = "itemid")]
    pub id: Option<i64>,
    #[serde(alias = "UserAssetID", alias = "userassetid")]
    pub user_asset_id: Option<i64>,
    #[serde(alias = "Purchased")]
    pub purchased: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct ItemActionForm {
    #[validate(required, one_of("buy", "delete"))]
    pub action: String,
}

fn asset_type_label(asset_type: AssetType) -> &'static str {
    match asset_type {
        AssetType::Hat => "Hat",
        AssetType::Tshirt => "Shirt",
        AssetType::Model => "Model",
        AssetType::Place => "Place",
        AssetType::Decal => "Decal",
        AssetType::Audio => "Audio",
        AssetType::Mesh => "Mesh",
        AssetType::Script => "Script",
    }
}

pub async fn show(auth: Auth<User>, Query(query): Query<ItemQuery>) -> laravel::Result<Response> {
    let current_user = auth.user().await?;
    let Some(item_id) = query.id else {
        return Err(laravel::abort(404));
    };

    let Some(item) = Asset::query()
        .filter(Asset::id.eq(item_id))
        .with(Asset::creator)
        .first()
        .await?
    else {
        return Err(laravel::abort(404));
    };

    if item.asset_type == AssetType::Place {
        return Ok(Redirect::to(format!("/Place.aspx?id={}", item.id)).into_response());
    }

    let is_creator = current_user.as_ref().is_some_and(|u| u.id == item.creator_id);
    let can_moderate_content = match &current_user {
        Some(u) => crate::badges::is_image_moderator(u).await?,
        None => false,
    };
    if !item.is_public && !is_creator && !can_moderate_content {
        return Err(laravel::abort(403));
    }

    if item.asset_type == AssetType::Model && !is_creator {
        if let Some(mut model_row) = Asset::find(item.id).await? {
            let next_views = model_row.views.saturating_add(1);
            let updated_at = model_row.updated_at;
            let _ = update!(model_row { views: next_views, updated_at }).await;
        }
        let _ = economy::record_stat_event(
            StatEventType::ModelView,
            item.creator_id,
            Some(item.id),
        )
        .await;
    }

    let already_owned = match &current_user {
        Some(user) => {
            UserAsset::query()
                .filter(UserAsset::user_id.eq(user.id) & UserAsset::asset_id.eq(item.id))
                .exists()
                .await?
        }
        None => false,
    };

    let now = laravel::now().timestamp();
    let updated_relative = relative_time(now.duration_since(item.updated_at).as_secs());
    let type_label = asset_type_label(item.asset_type);
    let creator_name = item.creator.username.clone();
    let price_robux = item.price_robux.unwrap_or(0);
    let can_buy = matches!(item.asset_type, AssetType::Hat | AssetType::Tshirt)
        && item.is_for_sale
        && !already_owned;
    let purchased = query.purchased.as_deref().is_some_and(|v| v == "1");

    Ok(view(
        "items.show",
        data! {
            current_user,
            item,
            type_label,
            creator_name,
            updated_relative,
            price_robux,
            can_buy,
            already_owned,
            is_creator,
            can_moderate_content,
            purchased,
        },
    )
    .into_response())
}

pub async fn action(
    auth: Auth<User>,
    Query(query): Query<ItemQuery>,
    Valid(form): Valid<ItemActionForm>,
) -> laravel::Result<Response> {
    let Some(item_id) = query.id else {
        return Err(laravel::abort(404));
    };

    let Some(buyer) = auth.user().await? else {
        return Ok(Redirect::to(format!(
            "/Login/Default.aspx?ReturnUrl=/Item.aspx%3FID%3D{item_id}"
        ))
        .into_response());
    };

    let Some(item) = Asset::find(item_id).await? else {
        return Err(laravel::abort(404));
    };

    if item.asset_type == AssetType::Place {
        return Ok(Redirect::to(format!("/Place.aspx?id={}", item.id)).into_response());
    }

    if form.action == "delete" {
        if let Some(owned) = UserAsset::query()
            .filter(UserAsset::user_id.eq(buyer.id) & UserAsset::asset_id.eq(item.id))
            .first()
            .await?
        {
            let was_equipped = owned.is_equipped;
            owned.delete().await?;
            if was_equipped {
                render::invalidate_avatar(buyer.id).await;
            }
        }
        return Ok(Redirect::to(format!("/Item.aspx?ID={item_id}")).into_response());
    }

    if !matches!(item.asset_type, AssetType::Hat | AssetType::Tshirt)
        || !item.is_for_sale
        || !item.is_public
    {
        invalid!("purchase" => "This item is not for sale.");
    }

    let lock = purchase_lock(buyer.id).await;
    let _guard = lock.lock().await;

    let Some(mut buyer) = User::find(buyer.id).await? else {
        return Err(laravel::abort(404));
    };

    let already_owned = UserAsset::query()
        .filter(UserAsset::user_id.eq(buyer.id) & UserAsset::asset_id.eq(item.id))
        .exists()
        .await?;
    if already_owned {
        return Ok(Redirect::to(format!("/Item.aspx?ID={item_id}")).into_response());
    }

    let price = item.price_robux.unwrap_or(0).max(0);
    if buyer.robux < price {
        invalid!("purchase" => "You do not have enough ROBUX to buy this item.");
    }

    if price > 0 {
        let new_balance = buyer.robux - price;
        update!(buyer { robux: new_balance }).await?;

        if item.creator_id != buyer.id
            && let Some(mut creator) = User::find(item.creator_id).await?
        {
            let creator_balance = creator.robux.saturating_add(price);
            let _ = update!(creator { robux: creator_balance }).await;
        }

        let _ = economy::record_catalog_sale(item.creator_id, buyer.id, item.id, price).await;
    }

    create!(UserAsset {
        user_id: buyer.id,
        asset_id: item.id,
        is_equipped: false,
    })
    .await?;

    Ok(Redirect::to(format!("/Item.aspx?ID={item_id}&Purchased=1")).into_response())
}
