use std::path::Path;

use laravel::auth::Auth;
use laravel::http::{IntoResponse, Redirect, Response, UploadedFile};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;
use tokio::fs;
use uuid::Uuid;

use crate::models::{Asset, AssetType, User, UserAsset};
use crate::render::{self, BodyColors};

pub const PALETTE: &[(i32, &str)] = &[
    (1, "#F2F3F2"),
    (208, "#E5E4DE"),
    (194, "#A3A2A4"),
    (199, "#635F61"),
    (26, "#1B2A34"),
    (21, "#C4281B"),
    (24, "#F5CD2F"),
    (226, "#FDEA8C"),
    (23, "#0D69AB"),
    (107, "#008F9B"),
    (102, "#6E99C9"),
    (11, "#80BBDB"),
    (45, "#B4D2E3"),
    (135, "#74869C"),
    (106, "#DA8540"),
    (105, "#E29B3F"),
    (141, "#27462C"),
    (28, "#287F46"),
    (37, "#4B974A"),
    (119, "#A4BD46"),
    (29, "#A1C48B"),
    (151, "#789081"),
    (38, "#A05F34"),
    (192, "#694027"),
    (104, "#6B327B"),
    (9, "#E8BAC7"),
    (101, "#DA8679"),
    (5, "#D7C599"),
    (153, "#957976"),
    (217, "#7C5C45"),
    (18, "#CC8E68"),
    (125, "#EAB891"),
];

fn color_hex(id: i32) -> &'static str {
    PALETTE
        .iter()
        .find(|(code, _)| *code == id)
        .map(|(_, hex)| *hex)
        .unwrap_or("#F5CD2F")
}

#[derive(Serialize)]
struct PaletteColor {
    id: i32,
    hex: &'static str,
}

#[derive(Serialize)]
struct WardrobeItem {
    user_asset_id: i64,
    asset_id: i64,
    name: String,
    is_equipped: bool,
}

#[laravel::input]
#[validate(anyone)]
pub struct CharacterActionForm {
    #[validate(required, one_of("color", "wear_hat", "wear_shirt", "remove_hat", "remove_shirt"))]
    pub action: String,
    pub part: Option<String>,
    pub color: Option<i32>,
    pub user_asset_id: Option<i64>,
}

#[laravel::input]
#[validate(anyone)]
pub struct UploadShirtForm {
    pub shirt_file: UploadedFile,
}

pub async fn show(auth: Auth<User>) -> laravel::Result<Response> {
    let Some(current_user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/My/Character.aspx").into_response());
    };

    let colors = BodyColors::from_json_str(&current_user.body_colors_json);
    let owned = UserAsset::query()
        .filter(UserAsset::user_id.eq(current_user.id))
        .with(UserAsset::asset)
        .order_by(UserAsset::created_at.desc())
        .get()
        .await?;

    let mut hats = Vec::new();
    let mut shirts = Vec::new();
    let mut equipped_hat: Option<WardrobeItem> = None;
    let mut equipped_shirt: Option<WardrobeItem> = None;

    for ua in owned {
        let item = WardrobeItem {
            user_asset_id: ua.id,
            asset_id: ua.asset_id,
            name: ua.asset.name.clone(),
            is_equipped: ua.is_equipped,
        };
        match ua.asset.asset_type {
            AssetType::Hat => {
                if ua.is_equipped && equipped_hat.is_none() {
                    equipped_hat = Some(WardrobeItem {
                        user_asset_id: item.user_asset_id,
                        asset_id: item.asset_id,
                        name: item.name.clone(),
                        is_equipped: true,
                    });
                }
                hats.push(item);
            }
            AssetType::Tshirt => {
                if ua.is_equipped && equipped_shirt.is_none() {
                    equipped_shirt = Some(WardrobeItem {
                        user_asset_id: item.user_asset_id,
                        asset_id: item.asset_id,
                        name: item.name.clone(),
                        is_equipped: true,
                    });
                }
                shirts.push(item);
            }
            _ => {}
        }
    }

    let palette: Vec<PaletteColor> = PALETTE.iter().map(|&(id, hex)| PaletteColor { id, hex }).collect();

    Ok(view(
        "my.character",
        data! {
            current_user,
            head_hex => color_hex(colors.head),
            torso_hex => color_hex(colors.torso),
            left_arm_hex => color_hex(colors.left_arm),
            right_arm_hex => color_hex(colors.right_arm),
            left_leg_hex => color_hex(colors.left_leg),
            right_leg_hex => color_hex(colors.right_leg),
            palette,
            hats,
            shirts,
            equipped_hat,
            equipped_shirt,
        },
    )
    .into_response())
}

pub async fn update_character(
    auth: Auth<User>,
    Valid(form): Valid<CharacterActionForm>,
) -> laravel::Result<Response> {
    let Some(mut user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/My/Character.aspx").into_response());
    };

    match form.action.as_str() {
        "color" => {
            if let (Some(part), Some(color_id)) = (form.part.as_deref(), form.color)
                && PALETTE.iter().any(|(id, _)| *id == color_id)
            {
                let mut colors = BodyColors::from_json_str(&user.body_colors_json);
                match part {
                    "head" => colors.head = color_id,
                    "torso" => colors.torso = color_id,
                    "left_arm" => colors.left_arm = color_id,
                    "right_arm" => colors.right_arm = color_id,
                    "left_leg" => colors.left_leg = color_id,
                    "right_leg" => colors.right_leg = color_id,
                    _ => {}
                }
                if let Ok(json) = serde_json::to_string(&colors) {
                    update!(user { body_colors_json: json }).await?;
                    render::invalidate_avatar(user.id).await;
                }
            }
        }
        "wear_hat" | "wear_shirt" => {
            let target_type = if form.action == "wear_hat" {
                AssetType::Hat
            } else {
                AssetType::Tshirt
            };
            if let Some(target_ua_id) = form.user_asset_id {
                let owned = UserAsset::query()
                    .filter(UserAsset::user_id.eq(user.id))
                    .with(UserAsset::asset)
                    .get()
                    .await?;
                let owns_target = owned.iter().any(|ua| {
                    ua.id == target_ua_id
                        && ua.asset.asset_type == target_type
                        && ua.asset.moderation_status != "rejected"
                });
                if owns_target {
                    for mut ua in owned {
                        if ua.asset.asset_type == target_type {
                            let should_equip = ua.id == target_ua_id;
                            if ua.is_equipped != should_equip {
                                update!(ua { is_equipped: should_equip }).await?;
                            }
                        }
                    }
                    render::invalidate_avatar(user.id).await;
                }
            }
        }
        "remove_hat" | "remove_shirt" => {
            let target_type = if form.action == "remove_hat" {
                AssetType::Hat
            } else {
                AssetType::Tshirt
            };
            let owned = UserAsset::query()
                .filter(UserAsset::user_id.eq(user.id) & UserAsset::is_equipped.eq(true))
                .with(UserAsset::asset)
                .get()
                .await?;
            for mut ua in owned {
                if ua.asset.asset_type == target_type {
                    update!(ua { is_equipped: false }).await?;
                }
            }
            render::invalidate_avatar(user.id).await;
        }
        _ => {}
    }

    Ok(Redirect::to("/My/Character.aspx").into_response())
}

pub async fn upload_shirt(
    auth: Auth<User>,
    Valid(form): Valid<UploadShirtForm>,
) -> laravel::Result<Response> {
    let Some(user) = auth.user().await? else {
        return Ok(Redirect::to("/Login/Default.aspx?ReturnUrl=/My/Character.aspx").into_response());
    };

    if form.shirt_file.size() == 0 || form.shirt_file.size() > 2 * 1024 * 1024 {
        invalid!("shirt_file" => "Shirt image must be between 1 byte and 2 MB.");
    }

    let bytes = form.shirt_file.bytes().await?;
    let ext = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        "jpg"
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        "gif"
    } else {
        invalid!("shirt_file" => "Please upload a valid PNG, JPEG, or GIF image.");
    };
    let filename = format!("{}.{ext}", Uuid::new_v4());
    let rel_path = format!("tshirts/{filename}");
    let disk_path = Path::new("storage/app/assets").join(&rel_path);
    if let Some(parent) = disk_path.parent() {
        fs::create_dir_all(parent).await?;
    }
    fs::write(&disk_path, &bytes).await?;

    let raw_name = Path::new(form.shirt_file.client_name())
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Shirt")
        .trim();
    let name: String = if raw_name.is_empty() {
        "Shirt".to_owned()
    } else {
        raw_name.chars().take(50).collect()
    };

    let asset = create!(Asset {
        creator_id: user.id,
        asset_type: AssetType::Tshirt,
        name: &name,
        description: "",
        is_public: true,
        storage_path: Some(rel_path),
    })
    .await?;

    let existing_shirts = UserAsset::query()
        .filter(UserAsset::user_id.eq(user.id) & UserAsset::is_equipped.eq(true))
        .with(UserAsset::asset)
        .get()
        .await?;
    for mut ua in existing_shirts {
        if ua.asset.asset_type == AssetType::Tshirt {
            update!(ua { is_equipped: false }).await?;
        }
    }

    create!(UserAsset {
        user_id: user.id,
        asset_id: asset.id,
        is_equipped: true,
    })
    .await?;

    render::invalidate_avatar(user.id).await;

    Ok(Redirect::to("/My/Character.aspx").into_response())
}
