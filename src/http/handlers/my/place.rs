use laravel::auth::Auth;
use laravel::http::{IntoResponse, Redirect, Response};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::models::{Asset, AssetType, User};

#[laravel::query]
pub struct PlaceConfigQuery {
    #[serde(alias = "PlaceID", alias = "placeid", alias = "ID", alias = "id")]
    pub place_id: Option<i64>,
}

#[laravel::query]
pub struct ItemConfigQuery {
    #[serde(alias = "ID", alias = "ItemID", alias = "itemid")]
    pub id: Option<i64>,
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdatePlaceForm {
    #[validate(required, min_length(1), max_length(50))]
    pub name: String,
    #[validate(max_length(1000))]
    pub description: Option<String>,
    #[validate(one_of("public", "friends"))]
    pub access: Option<String>,
    #[serde(default)]
    pub copy_locked: bool,
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateItemForm {
    #[validate(required, min_length(1), max_length(60))]
    pub name: String,
    #[validate(max_length(1000))]
    pub description: Option<String>,
    #[serde(default)]
    pub is_for_sale: bool,
    pub price_robux: Option<i64>,
    #[serde(default)]
    pub is_public: bool,
}

pub async fn show_place(
    auth: Auth<User>,
    Query(query): Query<PlaceConfigQuery>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/User.aspx").into_response());
    };

    let place = match query.place_id {
        Some(id) => Asset::find(id).await?,
        None => {
            Asset::query()
                .filter(Asset::creator_id.eq(current_user.id) & Asset::asset_type.eq(AssetType::Place))
                .order_by(Asset::id.asc())
                .first()
                .await?
        }
    };

    let Some(place) = place else {
        return Err(laravel::abort(404));
    };

    if place.asset_type != AssetType::Place {
        return Err(laravel::abort(404));
    }

    if place.creator_id != current_user.id && !current_user.is_admin {
        return Err(laravel::abort(403));
    }

    Ok(view(
        "my.place",
        data! {
            current_user,
            place,
        },
    )
    .into_response())
}

pub async fn update_place(
    auth: Auth<User>,
    Query(query): Query<PlaceConfigQuery>,
    Valid(form): Valid<UpdatePlaceForm>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/User.aspx").into_response());
    };

    let Some(place_id) = query.place_id else {
        return Err(laravel::abort(404));
    };

    let Some(mut place) = Asset::find(place_id).await? else {
        return Err(laravel::abort(404));
    };

    if place.asset_type != AssetType::Place {
        return Err(laravel::abort(404));
    }

    if place.creator_id != current_user.id && !current_user.is_admin {
        return Err(laravel::abort(403));
    }

    let is_public = form.access.as_deref() != Some("friends");
    let allow_copying = !form.copy_locked;
    let description = form.description.unwrap_or_default();

    update!(place {
        name: form.name.trim(),
        description,
        is_public,
        allow_copying,
    })
    .await?;

    Ok(Redirect::to(format!("/Place.aspx?id={place_id}")).into_response())
}

pub async fn show_item(
    auth: Auth<User>,
    Query(query): Query<ItemConfigQuery>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/User.aspx").into_response());
    };

    let Some(item_id) = query.id else {
        return Err(laravel::abort(404));
    };

    let Some(item) = Asset::find(item_id).await? else {
        return Err(laravel::abort(404));
    };

    if item.asset_type == AssetType::Place {
        return Ok(Redirect::to(format!("/My/Place.aspx?PlaceID={}", item.id)).into_response());
    }

    if item.creator_id != current_user.id && !current_user.is_admin {
        return Err(laravel::abort(403));
    }

    let type_label = match item.asset_type {
        AssetType::Hat => "Hat",
        AssetType::Tshirt => "Shirt",
        AssetType::Model => "Model",
        _ => "Item",
    };

    let can_sell = matches!(item.asset_type, AssetType::Hat | AssetType::Tshirt);
    let is_model = item.asset_type == AssetType::Model;

    Ok(view(
        "my.item",
        data! {
            current_user,
            item,
            type_label,
            can_sell,
            is_model,
        },
    )
    .into_response())
}

pub async fn update_item(
    auth: Auth<User>,
    Query(query): Query<ItemConfigQuery>,
    Valid(form): Valid<UpdateItemForm>,
) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/User.aspx").into_response());
    };

    let Some(item_id) = query.id else {
        return Err(laravel::abort(404));
    };

    let Some(mut item) = Asset::find(item_id).await? else {
        return Err(laravel::abort(404));
    };

    if item.creator_id != current_user.id && !current_user.is_admin {
        return Err(laravel::abort(403));
    }

    let can_sell = matches!(item.asset_type, AssetType::Hat | AssetType::Tshirt);
    let is_for_sale = can_sell && form.is_for_sale;
    let price_robux = if is_for_sale {
        let p = form.price_robux.unwrap_or(0);
        if p < 0 {
            invalid!("price_robux" => "Price must be 0 or greater.");
        }
        Some(p)
    } else {
        None
    };

    let description = form.description.unwrap_or_default();
    let is_public = if item.asset_type == AssetType::Model {
        form.is_public
    } else {
        item.is_public
    };
    let redirect_url = if item.asset_type == AssetType::Model {
        format!("/Model.aspx?id={item_id}")
    } else {
        format!("/Item.aspx?ID={item_id}")
    };

    update!(item {
        name: form.name.trim(),
        description,
        is_public,
        is_for_sale,
        price_robux,
    })
    .await?;

    Ok(Redirect::to(redirect_url).into_response())
}
