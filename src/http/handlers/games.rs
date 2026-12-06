use std::collections::HashMap;

use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::view::View;
use serde::Serialize;

use crate::models::{ActiveJob, Asset, AssetType, JobStatus, StatEvent, StatEventType, User};

const PAGE_SIZE: u64 = 15;
const DAY_SECS: i64 = 86_400;
const WEEK_SECS: i64 = 7 * 86_400;
const MONTH_SECS: i64 = 30 * 86_400;

#[laravel::query]
pub struct GamesQuery {
    #[serde(alias = "m", alias = "Mode")]
    pub mode: Option<String>,
    #[serde(alias = "t", alias = "Time")]
    pub timespan: Option<String>,
    #[serde(alias = "p", alias = "Page")]
    pub page: Option<u64>,
}

#[derive(Serialize)]
struct GameCard {
    id: i64,
    name: String,
    creator_id: i64,
    creator_name: String,
    visits: i64,
    plays_display: String,
    online_players: i32,
    thumbnail_path: Option<String>,
    updated_label: String,
}

pub async fn index(auth: Auth<User>, Query(params): Query<GamesQuery>) -> laravel::Result<View> {
    let current_user = auth.user().await?;
    let mode = normalize_mode(params.mode.as_deref());
    let timespan = normalize_timespan(params.timespan.as_deref());
    let page = params.page.unwrap_or(1).max(1);
    let offset = ((page - 1) * PAGE_SIZE) as usize;

    let mut q = Asset::query().filter(
        Asset::asset_type.eq(AssetType::Place)
            & Asset::is_public.eq(true)
            & Asset::moderation_status.ne("rejected"),
    );
    if mode == "Featured" {
        q = q.filter(Asset::is_featured.eq(true));
    }

    let active_jobs = ActiveJob::query()
        .filter(ActiveJob::status.eq(JobStatus::Running))
        .get()
        .await?;

    let mut players_by_place: HashMap<i64, i32> = HashMap::new();
    for job in active_jobs {
        *players_by_place.entry(job.place_id).or_insert(0) += job.player_count;
    }

    let now = laravel::now().timestamp();

    let (total_count, page_places, window_visits) = if mode == "MostPopular" && timespan != "AllTime" {
        let mut all_places = q.with(Asset::creator).get().await?;
        let window_secs = match timespan {
            "Now" | "PastDay" => DAY_SECS,
            "PastWeek" => WEEK_SECS,
            _ => MONTH_SECS,
        };

        let events = StatEvent::query()
            .filter(StatEvent::event_type.eq(StatEventType::PlaceVisit))
            .get()
            .await?;

        let mut window_visits: HashMap<i64, i64> = HashMap::new();
        for ev in events {
            if let Some(asset_id) = ev.asset_id
                && now.duration_since(ev.created_at).as_secs() <= window_secs
            {
                *window_visits.entry(asset_id).or_insert(0) += 1;
            }
        }

        all_places.sort_by(|a, b| {
            let online_cmp = if timespan == "Now" {
                let oa = players_by_place.get(&a.id).copied().unwrap_or(0);
                let ob = players_by_place.get(&b.id).copied().unwrap_or(0);
                ob.cmp(&oa)
            } else {
                std::cmp::Ordering::Equal
            };
            let va = window_visits.get(&a.id).copied().unwrap_or(0);
            let vb = window_visits.get(&b.id).copied().unwrap_or(0);
            online_cmp
                .then_with(|| vb.cmp(&va))
                .then_with(|| b.visits.cmp(&a.visits))
                .then_with(|| a.id.cmp(&b.id))
        });

        let total = all_places.len() as u64;
        let slice = all_places
            .into_iter()
            .skip(offset)
            .take(PAGE_SIZE as usize)
            .collect();
        (total, slice, Some(window_visits))
    } else {
        let total = q.clone().count().await?;
        let ordered = match mode {
            "RecentlyUpdated" => q.order_by(Asset::updated_at.desc()).order_by(Asset::id.desc()),
            _ => q.order_by(Asset::visits.desc()).order_by(Asset::id.asc()),
        };
        let slice = ordered
            .with(Asset::creator)
            .offset(offset as u64)
            .limit(PAGE_SIZE)
            .get()
            .await?;
        (total, slice, None)
    };

    let games: Vec<GameCard> = page_places
        .into_iter()
        .map(|place| {
            let online_players = players_by_place.get(&place.id).copied().unwrap_or(0);
            let plays_display = if let Some(ref map) = window_visits {
                let count = map.get(&place.id).copied().unwrap_or(0);
                let suffix = match timespan {
                    "Now" | "PastDay" => "today",
                    "PastWeek" => "this week",
                    _ => "this month",
                };
                format!("{} times {suffix}", format_commas(count))
            } else {
                format!("{} times", format_commas(place.visits))
            };
            GameCard {
                id: place.id,
                name: place.name,
                creator_id: place.creator_id,
                creator_name: place.creator.username.clone(),
                visits: place.visits,
                plays_display,
                online_players,
                thumbnail_path: place.thumbnail_path,
                updated_label: relative_time(now.duration_since(place.updated_at).as_secs()),
            }
        })
        .collect();

    let total_pages = total_count.div_ceil(PAGE_SIZE).max(1);
    let display_set = match mode {
        "RecentlyUpdated" => "Recently Updated".to_owned(),
        "Featured" => "Featured Games".to_owned(),
        _ => format!("Most Popular ({})", timespan_label(timespan)),
    };

    Ok(view(
        "games.index",
        data! {
            current_user,
            mode,
            timespan,
            display_set,
            page,
            total_pages,
            has_prev => page > 1,
            has_next => page < total_pages,
            prev_page => page.saturating_sub(1),
            next_page => page + 1,
            games,
        },
    ))
}

fn normalize_mode(raw: Option<&str>) -> &'static str {
    match raw.map(str::to_ascii_lowercase).as_deref() {
        Some("recentlyupdated") => "RecentlyUpdated",
        Some("featured") => "Featured",
        _ => "MostPopular",
    }
}

fn normalize_timespan(raw: Option<&str>) -> &'static str {
    match raw.map(str::to_ascii_lowercase).as_deref() {
        Some("pastday") => "PastDay",
        Some("pastweek") => "PastWeek",
        Some("pastmonth") => "PastMonth",
        Some("alltime") => "AllTime",
        _ => "Now",
    }
}

fn timespan_label(timespan: &str) -> &'static str {
    match timespan {
        "PastDay" => "Past Day",
        "PastWeek" => "Past Week",
        "PastMonth" => "Past Month",
        "AllTime" => "All-time",
        _ => "Now",
    }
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

pub(crate) fn relative_time(secs: i64) -> String {
    let secs = secs.max(0);
    if secs < 60 {
        return "just now".to_owned();
    }
    let mins = secs / 60;
    if mins < 60 {
        return if mins == 1 {
            "1 minute ago".to_owned()
        } else {
            format!("{mins} minutes ago")
        };
    }
    let hours = mins / 60;
    if hours < 24 {
        return if hours == 1 {
            "1 hour ago".to_owned()
        } else {
            format!("{hours} hours ago")
        };
    }
    let days = hours / 24;
    if days < 7 {
        return if days == 1 {
            "1 day ago".to_owned()
        } else {
            format!("{days} days ago")
        };
    }
    let weeks = days / 7;
    if weeks < 5 {
        return if weeks == 1 {
            "1 week ago".to_owned()
        } else {
            format!("{weeks} weeks ago")
        };
    }
    let months = days / 30;
    if months < 12 {
        return if months == 1 {
            "1 month ago".to_owned()
        } else {
            format!("{months} months ago")
        };
    }
    let years = days / 365;
    if years == 1 {
        "1 year ago".to_owned()
    } else {
        format!("{years} years ago")
    }
}
