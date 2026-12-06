use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use laravel::model::{create, update};
use serde::Serialize;
use tokio::sync::Mutex;

use crate::models::{
    Asset, RobuxTransaction, RobuxTransactionKind, StatEvent, StatEventType, User,
};

pub const DAILY_LOGIN_ROBUX: i64 = 10;
pub const PLACE_TRAFFIC_ROBUX: i64 = 1;

const DAY_SECS: i64 = 86_400;
const WEEK_SECS: i64 = 7 * 86_400;
const MONTH_SECS: i64 = 30 * 86_400;

#[derive(Default, Serialize)]
pub struct EarningsPeriod {
    pub login_award: i64,
    pub place_traffic_award: i64,
    pub sale_of_goods: i64,
    pub total: i64,
}

#[derive(Default, Serialize)]
pub struct EarningsSummary {
    pub past_day: EarningsPeriod,
    pub past_week: EarningsPeriod,
    pub past_month: EarningsPeriod,
    pub all_time: EarningsPeriod,
}

async fn login_award_lock(user_id: i64) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<i64, Arc<Mutex<()>>>>> = OnceLock::new();
    let map = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().await;
    guard
        .entry(user_id)
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

pub async fn award_daily_login(user_id: i64) -> laravel::Result<bool> {
    let lock = login_award_lock(user_id).await;
    let _guard = lock.lock().await;

    let now = laravel::now().timestamp();
    let latest = RobuxTransaction::query()
        .filter(
            RobuxTransaction::user_id.eq(user_id)
                & RobuxTransaction::kind.eq(RobuxTransactionKind::LoginAward),
        )
        .order_by(RobuxTransaction::created_at.desc())
        .first()
        .await?;

    if let Some(tx) = latest
        && now.duration_since(tx.created_at).as_secs() < DAY_SECS
    {
        return Ok(false);
    }

    let Some(mut user) = User::find(user_id).await? else {
        return Ok(false);
    };

    let next_robux = user.robux.saturating_add(DAILY_LOGIN_ROBUX);
    update!(user { robux: next_robux }).await?;

    create!(RobuxTransaction {
        user_id,
        kind: RobuxTransactionKind::LoginAward,
        amount: DAILY_LOGIN_ROBUX,
        related_asset_id: None::<i64>,
        related_user_id: None::<i64>,
    })
    .await?;

    Ok(true)
}

pub async fn award_place_visit(place: &Asset, visitor_id: Option<i64>) -> laravel::Result<()> {
    let _ = record_stat_event(StatEventType::PlaceVisit, place.creator_id, Some(place.id)).await;

    if visitor_id == Some(place.creator_id) {
        return Ok(());
    }

    let Some(mut creator) = User::find(place.creator_id).await? else {
        return Ok(());
    };

    let next_robux = creator.robux.saturating_add(PLACE_TRAFFIC_ROBUX);
    update!(creator { robux: next_robux }).await?;

    create!(RobuxTransaction {
        user_id: place.creator_id,
        kind: RobuxTransactionKind::PlaceTrafficAward,
        amount: PLACE_TRAFFIC_ROBUX,
        related_asset_id: Some(place.id),
        related_user_id: visitor_id.filter(|&id| id > 0),
    })
    .await?;

    Ok(())
}

pub async fn record_catalog_sale(
    seller_id: i64,
    buyer_id: i64,
    asset_id: i64,
    price: i64,
) -> laravel::Result<()> {
    if price <= 0 {
        return Ok(());
    }

    create!(RobuxTransaction {
        user_id: buyer_id,
        kind: RobuxTransactionKind::Purchase,
        amount: -price,
        related_asset_id: Some(asset_id),
        related_user_id: Some(seller_id),
    })
    .await?;

    if seller_id != buyer_id {
        create!(RobuxTransaction {
            user_id: seller_id,
            kind: RobuxTransactionKind::SaleOfGoods,
            amount: price,
            related_asset_id: Some(asset_id),
            related_user_id: Some(buyer_id),
        })
        .await?;
    }

    Ok(())
}

pub async fn earnings_summary(user_id: i64) -> laravel::Result<EarningsSummary> {
    let now = laravel::now().timestamp();
    let txs = RobuxTransaction::query()
        .filter(RobuxTransaction::user_id.eq(user_id))
        .get()
        .await?;

    let mut summary = EarningsSummary::default();

    for tx in txs {
        if tx.amount <= 0 {
            continue;
        }
        let age_secs = now.duration_since(tx.created_at).as_secs().max(0);
        add_tx_to_period(&mut summary.all_time, tx.kind, tx.amount);
        if age_secs <= MONTH_SECS {
            add_tx_to_period(&mut summary.past_month, tx.kind, tx.amount);
        }
        if age_secs <= WEEK_SECS {
            add_tx_to_period(&mut summary.past_week, tx.kind, tx.amount);
        }
        if age_secs <= DAY_SECS {
            add_tx_to_period(&mut summary.past_day, tx.kind, tx.amount);
        }
    }

    Ok(summary)
}

fn add_tx_to_period(period: &mut EarningsPeriod, kind: RobuxTransactionKind, amount: i64) {
    match kind {
        RobuxTransactionKind::LoginAward => {
            period.login_award = period.login_award.saturating_add(amount);
            period.total = period.total.saturating_add(amount);
        }
        RobuxTransactionKind::PlaceTrafficAward => {
            period.place_traffic_award = period.place_traffic_award.saturating_add(amount);
            period.total = period.total.saturating_add(amount);
        }
        RobuxTransactionKind::SaleOfGoods => {
            period.sale_of_goods = period.sale_of_goods.saturating_add(amount);
            period.total = period.total.saturating_add(amount);
        }
        RobuxTransactionKind::Purchase | RobuxTransactionKind::AdminAdjustment => {}
    }
}

pub async fn record_stat_event(
    event_type: StatEventType,
    user_id: i64,
    asset_id: Option<i64>,
) -> laravel::Result<()> {
    create!(StatEvent {
        event_type,
        user_id,
        asset_id,
    })
    .await?;
    Ok(())
}
