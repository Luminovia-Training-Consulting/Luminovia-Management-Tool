//! Reopen only future sessions on the selected local teaching day. Retain the
//! original financial snapshots. Use integer microseconds for the fraction
//! and round once per monetary amount, never once per session.
use super::*;
use crate::{
    invoice_repository::{
        period::{elapsed, utc},
        pricing::percent_split,
        records::cents,
        settlement::fixed,
    },
    platform_split::Budget,
    teaching_price::round_positive_half_up,
};
use jiff::{civil::Date, tz::TimeZone};
use std::collections::BTreeMap;
mod wire_read_dao;
const REVIEW: ReadError = ReadError::FinancialReview;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Request {
    p_claim_id: String,
    p_session_id: String,
    p_request_id: String,
}
struct Day {
    date: Date,
    ids: Vec<String>,
    by_date: BTreeMap<Date, i128>,
    released: i128,
    remaining: bool,
    now: Timestamp,
}
impl Day {
    async fn load(db: &mut PgConnection, session: &str, zone: &str) -> Result<Self> {
        let zone = TimeZone::get(zone).map_err(|_| INVALID)?;
        let rows = bounded(wire_read_dao::slots(db).await?)?;
        let mut slots = Vec::with_capacity(rows.len());
        let mut selection = None;
        let mut by_date = BTreeMap::new();
        for r in &rows {
            let id = text(r, "id")?;
            let start = stamp(text(r, "starts_at")?)?;
            let date = zone.to_datetime(start).date();
            let duration = i128::from(elapsed(start, stamp(text(r, "ends_at")?)?));
            if duration <= 0 {
                return Err(INVALID);
            }
            if id == session {
                selection = Some(date)
            }
            *by_date.entry(date).or_default() += duration;
            if flag(r, "active")? {
                slots.push((id, start, date, duration));
            }
        }
        let date = selection.ok_or(DENIED)?;
        let now = Timestamp::now();
        let mut ids = Vec::new();
        let mut released = 0;
        let mut remaining = false;
        for (id, start, day, duration) in slots {
            if day == date && start > now {
                ids.push(id.to_owned());
                released += duration
            } else {
                remaining = true
            }
        }
        Ok(Self {
            date,
            ids,
            by_date,
            released,
            remaining,
            now,
        })
    }
    fn portion(&self, daily: bool, amount: i64) -> Result<i64> {
        let total = if daily {
            self.by_date[&self.date] * self.by_date.len() as i128
        } else {
            self.by_date.values().sum()
        };
        round_positive_half_up(
            i128::from(amount)
                .checked_mul(self.released)
                .ok_or(REVIEW)?,
            total,
        )
        .map_err(|_| REVIEW)
    }
}
struct Offer {
    gross: Budget,
    platform: i64,
    net: Budget,
}
struct Price {
    listed: Budget,
    offer: Option<Offer>,
}
fn number(r: &PgRow, key: &str) -> Result<i64> {
    cents(text(r, key)?).map_err(|_| REVIEW)
}
fn money(n: i64) -> Result<String> {
    fixed(n.into())
}
impl Price {
    fn calculate(day: &Day, r: &PgRow, used: i64) -> Result<Self> {
        let unit = text(r, "rate_unit")?;
        let portion = |key: &str| day.portion(unit == "per_day", number(r, key)?);
        let rate = |key: &str, total: i64| {
            if unit == "fixed_total" {
                Ok(total)
            } else {
                number(r, key)
            }
        };
        let total = portion("total_amount")?;
        let mut listed = Budget {
            rate: rate("amount", total)?,
            total,
        };
        let Some(mode) = r.try_get::<Option<&str>, _>("pricing_mode")? else {
            return Ok(Self {
                listed,
                offer: None,
            });
        };
        let available = number(r, "ledger")
            .map_err(|_| REVIEW)?
            .checked_sub(used)
            .ok_or(REVIEW)?;
        if available <= 0 {
            return Err(REVIEW);
        }
        let total = portion("gross_total_amount")?.max(1).min(available);
        let gross = Budget {
            rate: rate("gross_amount", total)?,
            total,
        };
        let (net, platform) = if mode == "role_split" {
            let bp = number(r, "regular_percent")?;
            if bp > 10000 {
                return Err(REVIEW);
            }
            let split = percent_split(gross, bp)?;
            listed = Budget { rate: 0, total: 0 };
            (split.lecturer, i64::from(split.platform_basis_points))
        } else {
            let total = portion("lecturer_net_total_amount")?.min(gross.total);
            (
                Budget {
                    rate: rate("lecturer_net_amount", total)?,
                    total,
                },
                number(r, "platform_percent")?,
            )
        };
        Ok(Self {
            listed,
            offer: Some(Offer {
                gross,
                platform,
                net,
            }),
        })
    }
    async fn publish(&self, db: &mut PgConnection, day: &Day) -> Result<(String, i64)> {
        let key = crate::invoice_repository::request_keys::fresh()?;
        local_context!(&mut *db, "sick_job" => &key).await?;
        crate::invoice_repository::pricing::resolved_split(db).await?;
        if crate::invoice_repository::jobs::author_dao::sick(
            &key,
            &money(self.listed.rate)?,
            &money(self.listed.total)?,
            &utc(day.now),
        )
        .apply(db)
        .await?
            != 1
        {
            return Err(STALE);
        }
        if crate::invoice_repository::jobs::job_revision_dao::replacement(&key, &day.ids)
            .apply(db)
            .await?
            != day.ids.len() as u64
        {
            return Err(STALE);
        }
        let selected: Vec<String> = crate::invoice_repository::projection_dao::sick_topics()
            .scalar_all(&mut *db)
            .await?;
        crate::invoice_repository::jobs::author_dao::Topic::Replacement
            .save(db, &key, &selected)
            .await?;
        let Some(o) = &self.offer else {
            return Ok((key, 0));
        };
        let applied = wire_read_dao::offer(
            db,
            wire_read_dao::OfferArgs {
                key: &key,
                gross: money(o.gross.rate)?,
                gross_total: money(o.gross.total)?,
                platform: money(o.platform)?,
                platform_total: money(o.gross.total - o.net.total)?,
                net: money(o.net.rate)?,
                net_total: money(o.net.total)?,
            },
        )
        .await?;
        if applied.rows_affected() != 1 {
            return Err(STALE);
        }
        Ok((key, o.gross.total))
    }
}
async fn detach(db: &mut PgConnection, source: &Locked, day: &Day) -> Result<()> {
    let freed = wire_read_dao::release_slots(db, utc(day.now), &day.ids).await?;
    if freed.rows_affected() != day.ids.len() as u64 {
        return Err(STALE);
    }
    offers::emergency(db).await?;
    if day.remaining {
        return retire_pending(db, false).await;
    }
    close_assignment(db, &source.claim).await?;
    let capacity = source.capacity.saturating_sub(1).max(1);
    let retained = bounded(
        crate::invoice_repository::projection_dao::emergency_positions()
            .row_all(&mut *db)
            .await?,
    )?
    .len();
    let state = if source.capacity == 1 {
        "archived"
    } else if retained >= capacity as usize {
        "filled"
    } else {
        "published"
    };
    if crate::invoice_repository::jobs::job_revision_dao::sick(
        if source.capacity > 1 {
            i32::try_from(retained.max(1)).map_err(|_| STALE)?
        } else {
            1
        },
        state,
    )
    .apply(db)
    .await?
        == 0
    {
        return Err(STALE);
    }
    source.leave(db).await
}
async fn issue(
    db: &mut PgConnection,
    source: &Locked,
    r: &PgRow,
    day: &Day,
    used: i64,
) -> Result<(String, i32)> {
    if day.ids.is_empty()
        || !matches!(source.state.as_str(), "published" | "filled")
        || text(r, "status")? != "confirmed"
    {
        return Err(BAD);
    }
    if r.try_get::<Option<&str>, _>("course_run_id")?.is_some() {
        crate::invoice_repository::row_dao::sick_course()
            .optional(&mut *db)
            .await?
            .ok_or(BAD)?;
    }
    if flag(r, "personal")? || flag(r, "billed")? || flag(r, "reserved")? {
        return Err(REVIEW);
    }
    let price = Price::calculate(day, r, used)?;
    crate::invoice_repository::period::arm_stored_zone(db, text(r, "time_zone")?).await?;
    let (key, gross) = price.publish(db, day).await?;
    detach(db, source, day).await?;
    let count = i32::try_from(day.ids.len()).map_err(|_| INVALID)?;
    // An inconsistent withdrawal outside the lecturer view must still
    // be handled by the original, claim-wide retirement hook.
    let retired: bool = crate::invoice_repository::projection_dao::release_retired()
        .scalar_one(&mut *db)
        .await?;
    local_context!(&mut *db, "sick_day" => if retired { source.claim.as_str() } else { "" })
        .await?;
    crate::invoice_repository::insert_dao::sick_days(
        &mut *db,
        &key,
        &source.claim,
        day.date.to_string(),
        count,
        money(gross)?,
    )
    .await?;
    local_context!(&mut *db, "sick_day" => "").await?;
    crate::invoice_repository::insert_dao::release_write_events(
        &mut *db,
        &source.claim,
        "emergency_day_released",
    )
    .await?;
    audit(
        db,
        "assignment.emergency_day_released",
        &source.claim,
        json!({"job_id":key,"teaching_date":day.date.to_string(),"released_sessions":count}),
    )
    .await?;
    Ok((key, count))
}
pub(in crate::invoice_repository::jobs) async fn report(
    db: &mut PgConnection,
    p: Request,
) -> Result<Value> {
    let claim = id(&p.p_claim_id)?;
    let session = id(&p.p_session_id)?;
    let request = id(&p.p_request_id)?;
    authorize(db, Scope::Teacher, true).await?;
    request_lock(db, &request).await?;
    let source = Locked::acquire(db, claim, true).await?;
    if !source.own {
        return Err(DENIED);
    }
    let r = wire_read_dao::origin(db).await?.ok_or(DENIED)?;
    let day = Day::load(db, &session, text(&r, "time_zone")?).await?;
    let date = day.date.to_string();
    let payload = json!({"action":"emergency_day","claim_id":source.claim,"teaching_date":date});
    let prior =
        crate::invoice_repository::projection_dao::release_write_actions_for_request_id(&request)
            .record_optional::<(String, String)>(&mut *db)
            .await?;
    if let Some((old, _)) = &prior
        && serde_json::from_str::<Value>(old).map_err(|_| INVALID)? != payload
    {
        return Err(BAD);
    }
    let mut replay = None;
    let mut used = 0_i64;
    for entry in bounded(
        crate::invoice_repository::projection_dao::sick_days()
            .row_all(&mut *db)
            .await?,
    )? {
        if text(&entry, "teaching_date")? == date {
            replay = Some((
                entry.try_get::<String, _>("job_id")?,
                entry.try_get::<i32, _>("released_count")?,
            ));
        }
        used = used
            .checked_add(number(&entry, "released_gross")?)
            .ok_or(REVIEW)?;
    }
    let (key, count) = match replay {
        Some(pair) => pair,
        None if prior.is_some() => return Err(STALE),
        None => issue(db, &source, &r, &day, used).await?,
    };
    if let Some((_, recorded)) = prior {
        if key != recorded {
            return Err(STALE);
        }
    } else {
        crate::invoice_repository::insert_dao::release_write_actions(
            db,
            &request,
            &payload.to_string(),
            &key,
        )
        .await?;
    }
    Ok(json!({"job_id":key,"released_sessions":count,"teaching_date":date}))
}
