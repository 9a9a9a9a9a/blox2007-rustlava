use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

const CONFIG_PATH: &str = "storage/app/maintenance.json";
const LEGACY_FLAG_PATH: &str = "storage/app/maintenance";

#[derive(Clone, Debug, Deserialize, Serialize)]
struct MaintenanceConfig {
    enabled: bool,
    bypass_key: String,
}

struct MaintenanceState {
    enabled: AtomicBool,
    bypass_key: RwLock<String>,
}

fn load_initial() -> MaintenanceConfig {
    if let Ok(raw) = fs::read_to_string(CONFIG_PATH)
        && let Ok(mut parsed) = serde_json::from_str::<MaintenanceConfig>(&raw)
    {
        if parsed.bypass_key.trim().is_empty() {
            parsed.bypass_key = Uuid::new_v4().simple().to_string();
        }
        return parsed;
    }

    let enabled = Path::new(LEGACY_FLAG_PATH).exists();
    MaintenanceConfig {
        enabled,
        bypass_key: Uuid::new_v4().simple().to_string(),
    }
}

fn save_config(cfg: &MaintenanceConfig) -> std::io::Result<()> {
    let path = Path::new(CONFIG_PATH);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    fs::write(path, json)?;
    if Path::new(LEGACY_FLAG_PATH).exists() {
        let _ = fs::remove_file(LEGACY_FLAG_PATH);
    }
    Ok(())
}

fn state() -> &'static MaintenanceState {
    static STATE: OnceLock<MaintenanceState> = OnceLock::new();
    STATE.get_or_init(|| {
        let cfg = load_initial();
        MaintenanceState {
            enabled: AtomicBool::new(cfg.enabled),
            bypass_key: RwLock::new(cfg.bypass_key),
        }
    })
}

pub fn is_enabled() -> bool {
    state().enabled.load(Ordering::Relaxed)
}

pub fn bypass_key() -> String {
    state()
        .bypass_key
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub fn key_matches(candidate: &str) -> bool {
    let expected = bypass_key();
    if expected.is_empty() || candidate.len() != expected.len() {
        return false;
    }
    candidate
        .as_bytes()
        .iter()
        .zip(expected.as_bytes())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

pub fn set_enabled(enabled: bool) -> std::io::Result<()> {
    let cfg = MaintenanceConfig {
        enabled,
        bypass_key: bypass_key(),
    };
    save_config(&cfg)?;
    state().enabled.store(enabled, Ordering::Relaxed);
    Ok(())
}

pub fn set_bypass_key(new_key: String) -> std::io::Result<()> {
    let cfg = MaintenanceConfig {
        enabled: is_enabled(),
        bypass_key: new_key.clone(),
    };
    save_config(&cfg)?;
    *state().bypass_key.write().unwrap_or_else(|e| e.into_inner()) = new_key;
    Ok(())
}

pub fn regenerate_bypass_key() -> std::io::Result<String> {
    let key = Uuid::new_v4().simple().to_string();
    set_bypass_key(key.clone())?;
    Ok(key)
}
