use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::view::View;

use crate::models::{Asset, AssetType, User};

pub async fn show(auth: Auth<User>) -> laravel::Result<View> {
    let current_user = auth.user().await?;
    let cool_places = fetch_cool_places().await?;

    Ok(view(
        "home.default",
        data! {
            current_user,
            cool_places,
        },
    ))
}

async fn fetch_cool_places() -> laravel::Result<Vec<Asset>> {
    let featured = Asset::query()
        .filter(Asset::asset_type.eq(AssetType::Place) & Asset::is_public.eq(true) & Asset::is_featured.eq(true))
        .order_by(Asset::visits.desc())
        .order_by(Asset::id.asc())
        .limit(5)
        .get()
        .await?;

    if !featured.is_empty() {
        return Ok(featured);
    }

    Asset::query()
        .filter(Asset::asset_type.eq(AssetType::Place) & Asset::is_public.eq(true))
        .order_by(Asset::visits.desc())
        .order_by(Asset::id.asc())
        .limit(5)
        .get()
        .await
}
