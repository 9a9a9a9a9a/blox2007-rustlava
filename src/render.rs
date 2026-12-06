use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::{Deserialize, Serialize};
use tokio::fs;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::models::{Asset, AssetType};

const AVATAR_SCRIPT: &str = r#"
local head, torso, leftArm, rightArm, leftLeg, rightLeg, width, height, appearance, shirtUrl = ...
local players = game:GetService("Players")
local player = players:CreateLocalPlayer(0)
if appearance and appearance ~= "" then
	player.CharacterAppearance = appearance
end
player:LoadCharacter()
local char = player.Character
if char then
	local bc = Instance.new("BodyColors")
	bc.HeadColor = BrickColor.new(head)
	bc.TorsoColor = BrickColor.new(torso)
	bc.LeftArmColor = BrickColor.new(leftArm)
	bc.RightArmColor = BrickColor.new(rightArm)
	bc.LeftLegColor = BrickColor.new(leftLeg)
	bc.RightLegColor = BrickColor.new(rightLeg)
	bc.Parent = char
	if shirtUrl and shirtUrl ~= "" then
		local torsoPart = char:FindFirstChild("Torso")
		if torsoPart then
			local decal = torsoPart:FindFirstChild("roblox")
			if not decal then
				decal = Instance.new("Decal")
				decal.Name = "roblox"
				decal.Parent = torsoPart
			end
			decal.Texture = shirtUrl
		end
		local sg = Instance.new("ShirtGraphic")
		sg.Graphic = shirtUrl
		sg.Parent = char
	end
end
local tg = game:GetService("ThumbnailGenerator")
if (appearance and appearance ~= "") or (shirtUrl and shirtUrl ~= "") then
	tg:Click("PNG", width, height, true)
end
return tg:Click("PNG", width, height, true)
"#;

const PLACE_SCRIPT: &str = r#"
local url, width, height = ...
game:Load(url)
return game:GetService("ThumbnailGenerator"):Click("PNG", width, height, false)
"#;

const MODEL_SCRIPT: &str = r#"
local url, width, height = ...
local objects = game:GetObjects(url)
for _, obj in ipairs(objects) do
	obj.Parent = workspace
end
local tg = game:GetService("ThumbnailGenerator")
tg:Click("PNG", width, height, true)
return tg:Click("PNG", width, height, true)
"#;

const TEXTURE_SCRIPT: &str = r#"
local url, width, height = ...
return game:GetService("ThumbnailGenerator"):ClickTexture(url, "PNG", width, height)
"#;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct BodyColors {
    #[serde(default = "default_yellow")]
    pub head: i32,
    #[serde(default = "default_blue")]
    pub torso: i32,
    #[serde(default = "default_yellow")]
    pub left_arm: i32,
    #[serde(default = "default_yellow")]
    pub right_arm: i32,
    #[serde(default = "default_green")]
    pub left_leg: i32,
    #[serde(default = "default_green")]
    pub right_leg: i32,
}

fn default_yellow() -> i32 {
    24
}

fn default_blue() -> i32 {
    23
}

fn default_green() -> i32 {
    119
}

impl Default for BodyColors {
    fn default() -> Self {
        Self {
            head: 24,
            torso: 23,
            left_arm: 24,
            right_arm: 24,
            left_leg: 119,
            right_leg: 119,
        }
    }
}

impl BodyColors {
    pub fn from_json_str(raw: &str) -> Self {
        serde_json::from_str(raw).unwrap_or_default()
    }
}

#[derive(Serialize)]
struct BatchRequest<'a> {
    timeout: f64,
    script: ScriptPayload<'a>,
}

#[derive(Serialize)]
struct ScriptPayload<'a> {
    name: &'a str,
    script: &'a str,
    arguments: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct BatchResponse {
    result: Vec<serde_json::Value>,
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(45))
            .build()
            .expect("build render http client")
    })
}

async fn key_lock(key: &str) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = OnceLock::new();
    let map = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().await;
    guard
        .entry(key.to_owned())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

pub fn internal_asset_token() -> &'static str {
    static TOKEN: OnceLock<String> = OnceLock::new();
    TOKEN.get_or_init(|| Uuid::new_v4().to_string())
}

pub fn service_url() -> String {
    std::env::var("RENDER_SERVICE_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "http://127.0.0.1:64989".to_owned())
}

fn thumbs_dir(kind: &str) -> PathBuf {
    PathBuf::from("storage/app/thumbs").join(kind)
}

pub fn avatar_cache_path(user_id: i64, width: u32, height: u32) -> PathBuf {
    thumbs_dir("avatars").join(format!("{user_id}_{width}x{height}.png"))
}

pub fn asset_cache_path(asset_id: i64, width: u32, height: u32) -> PathBuf {
    thumbs_dir("assets").join(format!("{asset_id}_{width}x{height}.png"))
}

async fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).await?;
    }
    let tmp = path.with_extension(format!("png.{}.tmp", Uuid::new_v4()));
    fs::write(&tmp, bytes).await?;
    fs::rename(&tmp, path).await
}

async fn call_batch(name: &str, script: &str, arguments: Vec<serde_json::Value>) -> Result<Vec<u8>, String> {
    static RENDER_SERIAL: OnceLock<Mutex<()>> = OnceLock::new();
    let _serial_guard = RENDER_SERIAL.get_or_init(|| Mutex::new(())).lock().await;

    let job_id = format!("thumb-{}", Uuid::new_v4());
    let endpoint = format!("{}/jobs/{job_id}/batch", service_url());
    let payload = BatchRequest {
        timeout: 30.0,
        script: ScriptPayload {
            name,
            script,
            arguments,
        },
    };

    let response = http_client()
        .post(&endpoint)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("render service request failed: {e}"))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("render service returned {status}: {body}"));
    }

    let parsed: BatchResponse = response
        .json()
        .await
        .map_err(|e| format!("invalid render response json: {e}"))?;

    let b64 = parsed
        .result
        .first()
        .and_then(|v| v.as_str())
        .ok_or_else(|| "render service returned empty result".to_owned())?;

    let cleaned: String = b64.chars().filter(|c| !c.is_whitespace()).collect();
    BASE64
        .decode(cleaned)
        .map_err(|e| format!("failed to decode rendered png: {e}"))
}

pub async fn render_avatar(
    user_id: i64,
    colors: BodyColors,
    appearance_urls: &[String],
    shirt_url: Option<&str>,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    let path = avatar_cache_path(user_id, width, height);
    if let Ok(bytes) = fs::read(&path).await {
        return Ok(bytes);
    }

    let lock = key_lock(&format!("avatar:{user_id}:{width}x{height}")).await;
    let _guard = lock.lock().await;

    if let Ok(bytes) = fs::read(&path).await {
        return Ok(bytes);
    }

    let appearance = appearance_urls.join(";");
    let png = call_batch(
        "RenderAvatar",
        AVATAR_SCRIPT,
        vec![
            serde_json::json!(colors.head),
            serde_json::json!(colors.torso),
            serde_json::json!(colors.left_arm),
            serde_json::json!(colors.right_arm),
            serde_json::json!(colors.left_leg),
            serde_json::json!(colors.right_leg),
            serde_json::json!(width),
            serde_json::json!(height),
            serde_json::json!(appearance),
            serde_json::json!(shirt_url.unwrap_or("")),
        ],
    )
    .await?;

    if let Err(err) = write_atomic(&path, &png).await {
        tracing::warn!(%err, path = %path.display(), "failed to cache avatar thumbnail");
    }

    Ok(png)
}

pub async fn render_asset(
    asset: &Asset,
    app_url: &str,
    width: u32,
    height: u32,
) -> Result<Option<Vec<u8>>, String> {
    if let Some(rel) = asset.thumbnail_path.as_deref() {
        let public_path = Path::new("public").join(rel.trim_start_matches('/'));
        if let Ok(bytes) = fs::read(&public_path).await {
            return Ok(Some(bytes));
        }
    }

    let cache_path = asset_cache_path(asset.id, width, height);
    if let Ok(bytes) = fs::read(&cache_path).await {
        return Ok(Some(bytes));
    }

    let Some(storage_rel) = asset.storage_path.as_deref() else {
        return Ok(None);
    };
    let storage_file = Path::new("storage/app/assets").join(storage_rel.trim_start_matches('/'));
    if !storage_file.exists() {
        return Ok(None);
    }

    let lock = key_lock(&format!("asset:{}:{width}x{height}", asset.id)).await;
    let _guard = lock.lock().await;

    if let Ok(bytes) = fs::read(&cache_path).await {
        return Ok(Some(bytes));
    }

    let version = fs::metadata(&storage_file)
        .await
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let token = internal_asset_token();
    let asset_url = format!(
        "{}/Asset/?id={}&v={version}&token={token}",
        app_url.trim_end_matches('/'),
        asset.id
    );
    let (name, script) = match asset.asset_type {
        AssetType::Place => ("RenderPlace", PLACE_SCRIPT),
        AssetType::Tshirt | AssetType::Decal => ("RenderTexture", TEXTURE_SCRIPT),
        _ => ("RenderModel", MODEL_SCRIPT),
    };

    let png = call_batch(
        name,
        script,
        vec![
            serde_json::json!(asset_url),
            serde_json::json!(width),
            serde_json::json!(height),
        ],
    )
    .await?;

    if let Err(err) = write_atomic(&cache_path, &png).await {
        tracing::warn!(%err, path = %cache_path.display(), "failed to cache asset thumbnail");
    }

    Ok(Some(png))
}

pub async fn invalidate_avatar(user_id: i64) {
    let dir = thumbs_dir("avatars");
    let prefix = format!("{user_id}_");
    if let Ok(mut entries) = fs::read_dir(&dir).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            if entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(&prefix))
            {
                let _ = fs::remove_file(entry.path()).await;
            }
        }
    }
}

pub async fn invalidate_asset(asset_id: i64) {
    let dir = thumbs_dir("assets");
    let prefix = format!("{asset_id}_");
    if let Ok(mut entries) = fs::read_dir(&dir).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            if entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(&prefix))
            {
                let _ = fs::remove_file(entry.path()).await;
            }
        }
    }
}
