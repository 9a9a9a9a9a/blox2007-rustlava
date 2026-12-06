use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant};

use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TicketPurpose {
    Visit,
    Edit,
    Join,
    Upload,
}

#[derive(Clone, Debug)]
pub struct LaunchTicket {
    pub user_id: i64,
    pub asset_id: i64,
    pub purpose: TicketPurpose,
    pub job_id: Option<String>,
    pub expires_at: Instant,
}

fn store() -> &'static RwLock<HashMap<String, LaunchTicket>> {
    static STORE: OnceLock<RwLock<HashMap<String, LaunchTicket>>> = OnceLock::new();
    STORE.get_or_init(|| RwLock::new(HashMap::new()))
}

pub fn gameserver_secret() -> &'static str {
    static SECRET: OnceLock<String> = OnceLock::new();
    SECRET.get_or_init(|| {
        std::env::var("GAMESERVER_SECRET")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| Uuid::new_v4().to_string())
    })
}

pub fn constant_time_eq(candidate: &str, expected: &str) -> bool {
    if candidate.len() != expected.len() {
        return false;
    }
    candidate
        .as_bytes()
        .iter()
        .zip(expected.as_bytes())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

pub fn issue(
    user_id: i64,
    asset_id: i64,
    purpose: TicketPurpose,
    job_id: Option<String>,
    ttl: Duration,
) -> String {
    let token = Uuid::new_v4().to_string();
    let now = Instant::now();
    let ticket = LaunchTicket {
        user_id,
        asset_id,
        purpose,
        job_id,
        expires_at: now + ttl,
    };

    if let Ok(mut guard) = store().write() {
        guard.retain(|_, v| v.expires_at > now);
        guard.insert(token.clone(), ticket);
    }

    token
}

pub fn peek(token: &str, expected_purpose: TicketPurpose) -> Option<LaunchTicket> {
    let now = Instant::now();
    let guard = store().read().ok()?;
    let ticket = guard.get(token)?;
    if ticket.expires_at <= now || ticket.purpose != expected_purpose {
        return None;
    }
    Some(ticket.clone())
}

pub fn consume(token: &str, expected_purpose: TicketPurpose) -> Option<LaunchTicket> {
    let now = Instant::now();
    let mut guard = store().write().ok()?;
    let valid = guard
        .get(token)
        .is_some_and(|t| t.expires_at > now && t.purpose == expected_purpose);
    if !valid {
        return None;
    }
    guard.remove(token)
}

pub fn revoke_user(user_id: i64) {
    if user_id <= 0 {
        return;
    }
    if let Ok(mut guard) = store().write() {
        guard.retain(|_, v| v.user_id != user_id);
    }
}

pub fn authorized_asset_user(token: &str, asset_id: i64) -> Option<i64> {
    let now = Instant::now();
    let guard = store().read().ok()?;
    let ticket = guard.get(token)?;
    if ticket.expires_at <= now || ticket.asset_id != asset_id {
        return None;
    }
    match ticket.purpose {
        TicketPurpose::Visit | TicketPurpose::Edit | TicketPurpose::Upload => Some(ticket.user_id),
        TicketPurpose::Join => None,
    }
}
