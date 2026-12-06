use std::collections::{HashMap, HashSet};
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant};

const IN_GAME_TTL: Duration = Duration::from_secs(90);
const JOIN_GRACE_TTL: Duration = Duration::from_secs(25);
const ONLINE_WINDOW_SECS: i64 = 900;

#[derive(Clone, Debug)]
pub struct InGamePresence {
    pub place_id: i64,
    pub place_name: String,
    pub is_public: bool,
    pub job_id: Option<String>,
    pub joined_at: Instant,
    pub updated_at: Instant,
}

fn store() -> &'static RwLock<HashMap<i64, InGamePresence>> {
    static STORE: OnceLock<RwLock<HashMap<i64, InGamePresence>>> = OnceLock::new();
    STORE.get_or_init(|| RwLock::new(HashMap::new()))
}

pub fn set_in_game(
    user_id: i64,
    place_id: i64,
    place_name: impl Into<String>,
    is_public: bool,
    job_id: Option<String>,
) {
    if user_id <= 0 {
        return;
    }
    let now = Instant::now();
    let place_name = place_name.into();
    if let Ok(mut map) = store().write() {
        let joined_at = map
            .get(&user_id)
            .filter(|p| p.place_id == place_id && p.job_id == job_id)
            .map(|p| p.joined_at)
            .unwrap_or(now);
        map.insert(
            user_id,
            InGamePresence {
                place_id,
                place_name,
                is_public,
                job_id,
                joined_at,
                updated_at: now,
            },
        );
    }
}

pub fn touch_in_game(user_id: i64, place_id: i64, place_name: impl Into<String>, is_public: bool) {
    if user_id <= 0 {
        return;
    }
    let now = Instant::now();
    let place_name = place_name.into();
    if let Ok(mut map) = store().write() {
        if let Some(entry) = map.get_mut(&user_id)
            && entry.place_id == place_id
        {
            entry.place_name = place_name;
            entry.is_public = is_public;
            entry.updated_at = now;
            return;
        }
        map.insert(
            user_id,
            InGamePresence {
                place_id,
                place_name,
                is_public,
                job_id: None,
                joined_at: now,
                updated_at: now,
            },
        );
    }
}

pub fn clear_in_game(user_id: i64, place_id: Option<i64>) {
    if user_id <= 0 {
        return;
    }
    if let Ok(mut map) = store().write() {
        if let Some(pid) = place_id {
            if map.get(&user_id).is_some_and(|p| p.place_id == pid) {
                map.remove(&user_id);
            }
        } else {
            map.remove(&user_id);
        }
    }
}

pub fn clear_job(job_id: &str) {
    if let Ok(mut map) = store().write() {
        map.retain(|_, p| p.job_id.as_deref() != Some(job_id));
    }
}

pub fn sync_job_players(
    job_id: &str,
    place_id: i64,
    place_name: &str,
    is_public: bool,
    active_user_ids: &[i64],
) {
    let now = Instant::now();
    let active_set: HashSet<i64> = active_user_ids.iter().copied().filter(|&id| id > 0).collect();
    if let Ok(mut map) = store().write() {
        map.retain(|uid, p| {
            if p.job_id.as_deref() != Some(job_id) {
                return true;
            }
            if active_set.contains(uid) {
                return true;
            }
            p.joined_at.elapsed() < JOIN_GRACE_TTL
        });

        for uid in active_set {
            let joined_at = map
                .get(&uid)
                .filter(|p| p.place_id == place_id && p.job_id.as_deref() == Some(job_id))
                .map(|p| p.joined_at)
                .unwrap_or(now);
            map.insert(
                uid,
                InGamePresence {
                    place_id,
                    place_name: place_name.to_owned(),
                    is_public,
                    job_id: Some(job_id.to_owned()),
                    joined_at,
                    updated_at: now,
                },
            );
        }
    }
}

pub fn get_in_game(user_id: i64) -> Option<InGamePresence> {
    if user_id <= 0 {
        return None;
    }
    let found = store().read().ok()?.get(&user_id).cloned()?;
    if found.updated_at.elapsed() <= IN_GAME_TTL {
        return Some(found);
    }
    if let Ok(mut map) = store().write()
        && map
            .get(&user_id)
            .is_some_and(|p| p.updated_at.elapsed() > IN_GAME_TTL)
    {
        map.remove(&user_id);
    }
    None
}

pub fn is_online(
    user_id: i64,
    last_seen_at: Option<laravel::time::Timestamp>,
    now: laravel::time::Timestamp,
) -> bool {
    get_in_game(user_id).is_some()
        || last_seen_at.is_some_and(|seen| now.duration_since(seen).as_secs() < ONLINE_WINDOW_SECS)
}

pub fn online_location_label(user_id: i64, website_label: &str) -> String {
    match get_in_game(user_id) {
        Some(p) if p.is_public => p.place_name,
        Some(_) => "Game".to_owned(),
        None => website_label.to_owned(),
    }
}
