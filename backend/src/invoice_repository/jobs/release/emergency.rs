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
        let rows=bounded(sqlx::query("select s.id::text,s.starts_at::text,s.ends_at::text,s.released_at is null active from private.sick_slots s order by s.starts_at,s.id limit 50001 for update")
 .fetch_all(db).await?)?;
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
        sqlx::query("select set_config('luminovia.sick_job',$1,true)")
            .bind(&key)
            .execute(&mut *db)
            .await?;
        crate::invoice_repository::pricing::resolved_split(db).await?;
        let written = sqlx::query(crate::invoice_repository::business_activity::CREATED_SICK_NEW)
            .bind(&key)
            .bind(money(self.listed.rate)?)
            .bind(money(self.listed.total)?)
            .bind(utc(day.now))
            .execute(&mut *db)
            .await?;
        if written.rows_affected() != 1 {
            return Err(STALE);
        }
        let copied =
            sqlx::query(crate::invoice_repository::business_activity::REVIEWED_CREATED_SICK_TIMES)
                .bind(&key)
                .bind(&day.ids)
                .execute(&mut *db)
                .await?;
        if copied.rows_affected() != day.ids.len() as u64 {
            return Err(STALE);
        }
        let selected: Vec<String> =
            sqlx::query_scalar("select topic_id::text from private.sick_topics limit 50001")
                .fetch_all(&mut *db)
                .await?;
        sqlx::query(
            crate::invoice_repository::taxonomy::topics(
                db,
                &selected,
                crate::invoice_repository::taxonomy::sql::REPLACEMENT,
            )
            .await?,
        )
        .bind(&key)
        .execute(&mut *db)
        .await?;
        let Some(o) = &self.offer else {
            return Ok((key, 0));
        };
        let applied=sqlx::query("insert into private.sick_offer(job_id,organisation_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode,regular_percent,senior_percent,policy_version)
 select $1::text::uuid,organisation_id,$2::text::numeric,$3::text::numeric,$4::text::numeric,$5::text::numeric,$6::text::numeric,$7::text::numeric,currency,pricing_mode,regular_percent,senior_percent,policy_version from private.sick_pricing")
 .bind(&key).bind(money(o.gross.rate)?).bind(money(o.gross.total)?).bind(money(o.platform)?).bind(money(o.gross.total-o.net.total)?).bind(money(o.net.rate)?).bind(money(o.net.total)?).execute(db).await?;
        if applied.rows_affected() != 1 {
            return Err(STALE);
        }
        Ok((key, o.gross.total))
    }
}
async fn detach(db: &mut PgConnection, source: &Locked, day: &Day) -> Result<()> {
    let freed=sqlx::query("update private.sick_slots set released_at=$1::text::timestamptz where id=any($2::text[]::uuid[]) and released_at is null")
 .bind(utc(day.now)).bind(&day.ids).execute(&mut *db).await?;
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
        sqlx::query("select id from private.emergency_positions limit 50001")
            .fetch_all(&mut *db)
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
    sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_SICK_SOURCE)
        .bind(if source.capacity > 1 {
            i32::try_from(retained.max(1)).map_err(|_| STALE)?
        } else {
            1
        })
        .bind(state)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(STALE)?;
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
        sqlx::query("select id from private.sick_course for no key update")
            .fetch_optional(&mut *db)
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
    let retired: bool = sqlx::query_scalar("select allowed from private.release_retired")
        .fetch_one(&mut *db)
        .await?;
    sqlx::query("select set_config('luminovia.sick_day',$1,true)")
        .bind(if retired { source.claim.as_str() } else { "" })
        .execute(&mut *db)
        .await?;
    sqlx::query("insert into private.sick_days(job_id,source_claim_id,teaching_date,released_count,released_gross) values($1::text::uuid,$2::text::uuid,$3::text::date,$4,$5::text::numeric)")
 .bind(&key).bind(&source.claim).bind(day.date.to_string()).bind(count).bind(money(gross)?).execute(&mut *db).await?;
    sqlx::query("select set_config('luminovia.sick_day','',true)")
        .execute(&mut *db)
        .await?;
    sqlx::query("insert into private.release_write_events(claim_id,actor_id,event_type) values($1::text::uuid,auth.uid(),'emergency_day_released')").bind(&source.claim).execute(&mut *db).await?;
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
    let r=sqlx::query("select c.status,o.course_run_id::text,o.time_zone,o.rate_unit,o.amount::text,o.total_amount::text,o.gross_amount::text,o.gross_total_amount::text,
 o.pricing_mode,o.lecturer_net_amount::text,o.lecturer_net_total_amount::text,o.regular_percent::text,o.platform_percent::text,o.ledger::text,o.personal,o.billed,o.reserved
 from private.emergency_origin o join private.release_write_claims c using(id)").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let day = Day::load(db, &session, text(&r, "time_zone")?).await?;
    let date = day.date.to_string();
    let payload = json!({"action":"emergency_day","claim_id":source.claim,"teaching_date":date});
    let prior=sqlx::query_as::<_,(String,String)>("select payload::text,result::text from private.release_write_actions where request_id=$1::text::uuid").bind(&request).fetch_optional(&mut *db).await?;
    if let Some((old, _)) = &prior
        && serde_json::from_str::<Value>(old).map_err(|_| INVALID)? != payload
    {
        return Err(BAD);
    }
    let mut replay = None;
    let mut used = 0_i64;
    for entry in bounded(sqlx::query("select job_id::text,teaching_date::text,released_count,released_gross::text from private.sick_days limit 50001").fetch_all(&mut *db).await?)?{
 if text(&entry,"teaching_date")?==date{replay=Some((entry.try_get::<String,_>("job_id")?,entry.try_get::<i32,_>("released_count")?));}
 used=used.checked_add(number(&entry,"released_gross")?).ok_or(REVIEW)?;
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
        sqlx::query("insert into private.release_write_actions(actor_id,request_id,payload,result) values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::uuid)").bind(request).bind(payload.to_string()).bind(&key).execute(db).await?;
    }
    Ok(json!({"job_id":key,"released_sessions":count,"teaching_date":date}))
}
