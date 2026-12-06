use laravel::db::seeder;
use laravel::model::{create, update};

use crate::models::{Asset, AssetType, Badge, BadgeCategory, User, UserAsset};

const ROBLOX_DEFAULT_BODY_COLORS: &str =
    r#"{"head":24,"torso":1,"left_arm":26,"right_arm":26,"left_leg":26,"right_leg":26}"#;

async fn ensure_equipped(user_id: i64, asset_id: i64) -> laravel::Result<()> {
    let owned = UserAsset::query()
        .filter(UserAsset::user_id.eq(user_id) & UserAsset::asset_id.eq(asset_id))
        .first()
        .await?;
    if let Some(mut ua) = owned {
        if !ua.is_equipped {
            update!(ua { is_equipped: true }).await?;
        }
    } else {
        create!(UserAsset {
            user_id,
            asset_id,
            is_equipped: true,
        })
        .await?;
    }
    Ok(())
}

fn configured_roblox_admin_password() -> Option<String> {
    std::env::var("ROBLOX_ADMIN_PASSWORD")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

pub async fn sync_roblox_admin_password() {
    if laravel::config().app.env.as_str() == "testing" {
        return;
    }

    let Some(password) = configured_roblox_admin_password() else {
        return;
    };

    let Ok(Some(mut user)) = User::query().filter(User::username.eq("ROBLOX")).first().await else {
        return;
    };

    if crate::password::verify(&password, &user.password).await {
        return;
    }

    if let Ok(password_hash) = crate::password::hash(&password).await {
        let _ = update!(user { password: password_hash }).await;
    }
}

#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    let configured_password = configured_roblox_admin_password();

    let roblox = match User::query().filter(User::username.eq("ROBLOX")).first().await? {
        Some(mut user) => {
            let needs_colors = user.body_colors_json.trim().is_empty();
            match (configured_password, needs_colors) {
                (Some(password), true) => {
                    let password_hash = crate::password::hash(&password).await?;
                    update!(user {
                        password: password_hash,
                        body_colors_json: ROBLOX_DEFAULT_BODY_COLORS,
                    })
                    .await?;
                }
                (Some(password), false) => {
                    let password_hash = crate::password::hash(&password).await?;
                    update!(user { password: password_hash }).await?;
                }
                (None, true) => {
                    update!(user {
                        body_colors_json: ROBLOX_DEFAULT_BODY_COLORS,
                    })
                    .await?;
                }
                (None, false) => {}
            }
            user
        }
        None => {
            let password = match configured_password {
                Some(p) => p,
                None => {
                    let generated = format!("rbx-{}", uuid::Uuid::new_v4());
                    eprintln!("Generated ROBLOX admin password: {generated}");
                    generated
                }
            };
            let password_hash = crate::password::hash(&password).await?;
            create!(User {
                username: "ROBLOX",
                email: None::<String>,
                password: password_hash,
                blurb: "Welcome to ROBLOX!",
                body_colors_json: ROBLOX_DEFAULT_BODY_COLORS,
                is_admin: true,
            })
            .await?
        }
    };

    seed_places(&roblox).await?;
    seed_models(&roblox).await?;
    seed_catalog_hats(&roblox).await?;
    seed_catalog_tshirts(&roblox).await?;
    seed_badges(&roblox).await?;
    crate::http::handlers::forum::ensure_default_forums().await?;

    Ok(())
}

async fn seed_places(roblox: &User) -> laravel::Result<()> {
    let places = [
        ("Crossroads", "", "places/crossroads.rbxl", true, true),
        (
            "Community Building's Place",
            "",
            "places/community_building.rbxl",
            true,
            true,
        ),
        ("Chaos Canyon", "", "places/chaos_canyon.rbxl", true, true),
        (
            "Rocket Arena",
            "This map goes back to the basics: rockets, jetboots, and blowing up bridges. Out-maneuver your foes using your jetboots, cut off their escape by nuking the bridges, and rain doom down upon them using a rapid-fire rocket launcher. But don't fall in the lava - ouch!",
            "places/rocket_arena.rbxl",
            true,
            true,
        ),
        (
            "Santa's Winter Stronghold",
            "",
            "places/santas_winter_stronghold.rbxl",
            true,
            true,
        ),
        ("Glass Houses", "", "places/glass_houses.rbxl", true, true),
        (
            "HauntedMansion's Place",
            "",
            "places/haunted_mansion.rbxl",
            true,
            true,
        ),
        (
            "Happy Home in Robloxia",
            "",
            "places/happy_home_in_robloxia.rbxl",
            true,
            true,
        ),
        (
            "Empty Baseplate",
            "Tabula Rasa.",
            "places/empty_baseplate.rbxl",
            false,
            true,
        ),
        (
            "Starting BrickBattle Map",
            "A basic map with weapons, teams, and the leaderboard. Use this as a base to build BrickBattle maps. This map is still pretty empty - add your own scenery to personalize your battles!",
            "places/starting_brickbattle_map.rbxl",
            false,
            true,
        ),
    ];

    for (name, description, storage_path, is_featured, allow_copying) in places {
        let existing = Asset::query()
            .filter(
                Asset::creator_id.eq(roblox.id)
                    & Asset::asset_type.eq(AssetType::Place)
                    & Asset::name.eq(name),
            )
            .first()
            .await?;

        if let Some(mut asset) = existing {
            update!(asset {
                description,
                is_public: true,
                is_featured,
                allow_copying,
                storage_path: Some(storage_path.to_owned()),
            })
            .await?;
        } else {
            create!(Asset {
                creator_id: roblox.id,
                asset_type: AssetType::Place,
                name,
                description,
                is_public: true,
                is_featured,
                allow_copying,
                max_players: 8,
                storage_path: Some(storage_path.to_owned()),
            })
            .await?;
        }
    }

    Ok(())
}

async fn seed_models(roblox: &User) -> laravel::Result<()> {
    let models = [
        (
            "Neutral Spawn Location",
            "A spawn location that anyone can use.",
            "models/53326.rbxm",
        ),
        ("Green Team Spawn Location", "", "models/53321.rbxm"),
        ("Yellow Team Spawn Location", "", "models/53320.rbxm"),
        ("Blue Team Spawn Location", "", "models/53319.rbxm"),
        ("Red Team Spawn Location", "", "models/53318.rbxm"),
        (
            "Leaderboard",
            "Linked leaderboard for free-for-all and team deathmatch games.",
            "models/53310.rbxm",
        ),
        (
            "A Very Bloxflakes Christmas Billboard",
            "Buy the flakes or Santa gets it!",
            "models/50514.rbxm",
        ),
        ("Blox Mart Billboard", "Shop smart. Shop Blox Mart.", "models/50511.rbxm"),
        ("Blox News Billboard", "A REAL news station.", "models/50508.rbxm"),
        ("Boat for Sale", "USS Brickbourne.", "models/50504.rbxm"),
    ];

    for (name, description, storage_path) in models {
        let existing = Asset::query()
            .filter(
                Asset::creator_id.eq(roblox.id)
                    & Asset::asset_type.eq(AssetType::Model)
                    & Asset::name.eq(name),
            )
            .first()
            .await?;

        if let Some(mut asset) = existing {
            update!(asset {
                description,
                storage_path: Some(storage_path.to_owned()),
            })
            .await?;
        } else {
            create!(Asset {
                creator_id: roblox.id,
                asset_type: AssetType::Model,
                name,
                description,
                is_public: true,
                allow_copying: true,
                storage_path: Some(storage_path.to_owned()),
            })
            .await?;
        }
    }

    Ok(())
}

async fn seed_catalog_hats(roblox: &User) -> laravel::Result<()> {
    let hats = [
        (
            "Red Baseball Cap",
            7,
            "This hat isn't worn out, it's well loved! Colored a bombastic red, with a stylish looking R that leaves no doubt which game you are playing.",
            "hats/1028606.rbxm",
        ),
        (
            "Lavender Baseball Cap",
            9,
            "This pink and lavender baseball cap has a picture of a pony on it! Who doesn't like ponies?",
            "hats/1031324.rbxm",
        ),
        (
            "Blue Baseball Cap",
            25,
            "A nice blue baseball cap with the Bricksmith logo on it. Great to keep the sun out of your eyes while you are constructing your latest masterpiece. Thanks president.",
            "hats/1028728.rbxm",
        ),
        ("Question Mark", 50, "???", "hats/1028826.rbxm"),
        (
            "Green Baseball Cap",
            75,
            "Are you an up and coming Roblox tycoon? Cannot afford your top hat yet? Indicate to others that you are a scrappy entrepreneur out to make green with this garish cap.",
            "hats/1028842.rbxm",
        ),
        (
            "Arrow Hat",
            80,
            "\"It's not fake, Mom. I got my head pierced.\"",
            "hats/1036705.rbxm",
        ),
        (
            "Really Ugly Yellow Baseball Cap",
            90,
            "Ick! This hat looks awful! Who would want to be caught dead wearing one of these? If you have any sense at all, you'll spend your money on something else.",
            "hats/1034433.rbxm",
        ),
        (
            "Police Cap",
            100,
            "Join the thin blue line! With this hat, you'll be looking good whether you're handing out speeding tickets to your fellow Robloxians, or just chillin' at the donut shack.",
            "hats/1028793.rbxm",
        ),
        (
            "Straw Hat",
            100,
            "Made from the finest straws.",
            "hats/1033722.rbxm",
        ),
        (
            "Red Stetson",
            125,
            "This wide brim stetson hat is ideal for outdoor adventure. Dyed a flamboyant red, this hat is suitable for mounties and British pop stars.",
            "hats/1029668.rbxm",
        ),
        (
            "Princess Hat",
            130,
            "A hat fit for any princess. Get yours today!",
            "hats/1032641.rbxm",
        ),
        (
            "Viking Helm",
            150,
            "A sturdy Nordic helm fit for Erik the Red! Your enemies will admire your helmet's fine gold trim and ivory horns whilst you pillage their villages and set fire to all that you see!",
            "hats/1028720.rbxm",
        ),
        ("LOL Sign", 160, "LOL.", "hats/1037450.rbxm"),
        (
            "Striped Hat",
            250,
            "One hat, two hat. Red hat, white hat. Here is a fat cat hat. This fat cat hat has fat red stripes. On the head this fat cat hat sat. \"Wear this hat or I will beat Matt!\" said the Cat in the Hat.",
            "hats/1031492.rbxm",
        ),
        (
            "Brown Cowboy Hat",
            300,
            "You'll be home, home on the range with this hat. Actually, if you're on the range without one, then you're not at home at all. You're trespassing. People get shot for that, so it's best to play it safe. Buy me.",
            "hats/1029597.rbxm",
        ),
        (
            "Tan Stetson",
            400,
            "This military-grade Stetson hat is meant to be part of a uniform for calvary or rangers. Nothing inspires dread in the hearts of your enemies like a Stetson!",
            "hats/1029673.rbxm",
        ),
        (
            "Sombrero",
            500,
            "This festive hat is great for visiting desert maps and for attending parties. Guaranteed to make you popular *. Ole! * Guarantee void in Tennessee.",
            "hats/1028804.rbxm",
        ),
        (
            "Tiara",
            900,
            "This silver tiara is made for the fashion-savvy girl (or boy?). Buy this tiara and be the next Statue of Liberty.",
            "hats/1031418.rbxm",
        ),
        (
            "Fedora",
            1000,
            "A black felt fedora. Ideal for 1920s journalists, detectives, and Linux hackers. This hat demonstrates good taste and exudes class.",
            "hats/1029025.rbxm",
        ),
        (
            "Jester's Cap",
            1500,
            "Entertain your friends and make a fool of yourself (literally, ha!) with this hat. Why does it cost so much?",
            "hats/1037673.rbxm",
        ),
        (
            "White Cowboy Hat",
            1750,
            "Rich oil tycoons wear white cowboy hats and drive huge Cadillacs with enormous cow horns adorning the fender. You're either in the club or you're not. Pony up, partner.",
            "hats/1029602.rbxm",
        ),
        (
            "Pirate Captain's Hat",
            2500,
            "Arrr, har is a great hat. Gar. Tis fine enough for the scurviest gentleman o' fortune who evar sailed the seven seas! Aye! Buy it now or walk de plank!",
            "hats/1028859.rbxm",
        ),
        (
            "Purple Banded Top Hat",
            5000,
            "This dapper accouterment is a symbol of wealth and prestige. Perfect for Victorian Balls and award ceremonies.",
            "hats/1028715.rbxm",
        ),
    ];

    for (name, price, description, storage_path) in hats {
        let existing = Asset::query()
            .filter(
                Asset::creator_id.eq(roblox.id)
                    & Asset::asset_type.eq(AssetType::Hat)
                    & Asset::name.eq(name),
            )
            .first()
            .await?;

        let asset = if let Some(mut asset) = existing {
            update!(asset {
                description,
                price_robux: Some(price),
                is_for_sale: true,
                storage_path: Some(storage_path.to_owned()),
            })
            .await?;
            asset
        } else {
            create!(Asset {
                creator_id: roblox.id,
                asset_type: AssetType::Hat,
                name,
                description,
                is_public: true,
                is_for_sale: true,
                price_robux: Some(price),
                storage_path: Some(storage_path.to_owned()),
            })
            .await?
        };

        if name == "Pirate Captain's Hat" {
            ensure_equipped(roblox.id, asset.id).await?;
        }
    }

    Ok(())
}

async fn seed_catalog_tshirts(roblox: &User) -> laravel::Result<()> {
    let tshirts = [(
        "Pirate",
        10,
        "Arrr!",
        "tshirts/pirate.jpg",
    )];

    for (name, price, description, storage_path) in tshirts {
        let existing = Asset::query()
            .filter(
                Asset::creator_id.eq(roblox.id)
                    & Asset::asset_type.eq(AssetType::Tshirt)
                    & Asset::name.eq(name),
            )
            .first()
            .await?;

        let asset = if let Some(mut asset) = existing {
            update!(asset {
                description,
                is_public: true,
                price_robux: Some(price),
                is_for_sale: true,
                storage_path: Some(storage_path.to_owned()),
            })
            .await?;
            asset
        } else {
            create!(Asset {
                creator_id: roblox.id,
                asset_type: AssetType::Tshirt,
                name,
                description,
                is_public: true,
                is_for_sale: true,
                price_robux: Some(price),
                storage_path: Some(storage_path.to_owned()),
            })
            .await?
        };

        if name == "Pirate" {
            ensure_equipped(roblox.id, asset.id).await?;
            crate::render::invalidate_avatar(roblox.id).await;
        }
    }

    Ok(())
}

async fn seed_badges(roblox: &User) -> laravel::Result<()> {
    let defs = [
        (
            "administrator",
            "Administrator",
            "This badge identifies an account as belonging to a Roblox administrator.",
            BadgeCategory::Community,
            "images/Badges/Administrator-75x75.png",
            true,
        ),
        (
            "forum-moderator",
            "Forum Moderator",
            "Users with this badge are forum moderators.",
            BadgeCategory::Community,
            "images/Badges/ForumModerator-75x75.png",
            false,
        ),
        (
            "image-moderator",
            "Image Moderator",
            "Users with this badge are image moderators.",
            BadgeCategory::Community,
            "images/Badges/ImageModerator-75x75.png",
            false,
        ),
        (
            "homestead",
            "Homestead",
            "The homestead badge is earned by having your personal place visited 100 times.",
            BadgeCategory::Builder,
            "images/Badges/Homestead-70x75.jpg",
            true,
        ),
        (
            "bricksmith",
            "Bricksmith",
            "Once your place has been visited 1000 times, you will receive this award.",
            BadgeCategory::Builder,
            "images/Badges/Bricksmith-54x75.jpg",
            true,
        ),
        (
            "friendship",
            "Friendship",
            "This badge is given to players who have made at least 20 friends.",
            BadgeCategory::Friendship,
            "images/Badges/Friendship-75x75.jpg",
            false,
        ),
        (
            "inviter",
            "Inviter",
            "Awarded to citizens who successfully recruit three or more fellow explorers.",
            BadgeCategory::Friendship,
            "images/Badges/Inviter-75x75.png",
            false,
        ),
        (
            "combat-initiation",
            "Combat Initiation",
            "Given to any player who has accumulated 10 victories in battle.",
            BadgeCategory::Combat,
            "images/Badges/CombatInitiation-75x75.jpg",
            false,
        ),
        (
            "warrior",
            "Warrior",
            "To earn this badge, you must rack up 100 knockouts.",
            BadgeCategory::Combat,
            "images/Badges/Warrior-75x75.jpg",
            false,
        ),
        (
            "bloxxer",
            "Bloxxer",
            "Given to the warrior who has bloxxed at least 250 enemies.",
            BadgeCategory::Combat,
            "images/Badges/Bloxxer-75x75.jpg",
            false,
        ),
        (
            "veteran",
            "Veteran",
            "Awarded to citizens who have played ROBLOX for at least a year.",
            BadgeCategory::Community,
            "images/Badges/Veteran-75x75.png",
            true,
        ),
    ];

    for (slug, name, description, category, image_path, _) in defs {
        if Badge::query().filter(Badge::slug.eq(slug)).first().await?.is_none() {
            create!(Badge {
                slug,
                name,
                description,
                category,
                image_path,
            })
            .await?;
        }
    }

    crate::badges::sync_user_badges(roblox).await?;

    Ok(())
}
