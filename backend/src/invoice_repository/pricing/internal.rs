//! Internal teaching revenue belongs to the platform. This command never
//! generates an invoice or changes a lecturer's accepted compensation.
use super::{
    BAD, INVALID, LIMIT, ReadError, Result, bounded, cents, money, parse, parse_uuid_bytes, text,
};
use crate::{
    invoice_repository::{commission::window, period::stamp},
    teaching_price::{BreakWindow, Mode, PriceInput, calculate},
};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Batch {
    p_prices: Vec<Value>,
}
struct Change {
    amount: i128,
    expected: Option<i128>,
    calculation: Option<Value>,
}
fn decimal(raw: &Value, max: i128) -> Result<i128> {
    let n = crate::dashboard::cents(raw.as_number().ok_or(BAD)?).map_err(|_| BAD)? as i128;
    (1..=max).contains(&n).then_some(n).ok_or(BAD)
}
fn amount(raw: &Value) -> Result<i128> {
    decimal(raw, 100_000_000)
}
fn units(raw: &Value) -> Result<i128> {
    decimal(raw, 3200)
}

impl Batch {
    fn changes(self) -> Result<BTreeMap<String, Change>> {
        if !(1..=120).contains(&self.p_prices.len()) {
            return Err(BAD);
        }
        let mut changes = BTreeMap::new();
        for v in self.p_prices {
            if v.as_object()
                .ok_or(BAD)?
                .keys()
                .any(|k| !matches!(k.as_str(), "job_id" | "amount" | "expected" | "calculation"))
            {
                return Err(BAD);
            }
            let id = v["job_id"].as_str().ok_or(BAD)?.to_ascii_lowercase();
            parse_uuid_bytes(&id).map_err(|_| BAD)?;
            let expected = match v.get("expected").ok_or(BAD)? {
                Value::Null => None,
                x => Some(amount(x)?),
            };
            let calculation = v.get("calculation").cloned();
            if calculation.as_ref().is_some_and(|v| !v.is_object()) {
                return Err(BAD);
            }
            let change = Change {
                amount: amount(&v["amount"])?,
                expected,
                calculation,
            };
            if changes.insert(id, change).is_some() {
                return Err(BAD);
            }
        }
        Ok(changes)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Break {
    index: usize,
    start: String,
    end: String,
}
fn local(day: Date, clock: &str, zone: &TimeZone) -> Result<Timestamp> {
    if clock.len() != 5
        || clock.as_bytes()[2] != b':'
        || !clock
            .bytes()
            .enumerate()
            .all(|(i, c)| i == 2 || c.is_ascii_digit())
    {
        return Err(BAD);
    }
    let hour = clock[..2].parse::<i8>().map_err(|_| BAD)?;
    let minute = clock[3..].parse::<i8>().map_err(|_| BAD)?;
    if hour > 23 || minute > 59 {
        return Err(BAD);
    }
    zone.to_ambiguous_timestamp(day.at(hour, minute, 0, 0))
        .unambiguous()
        .map_err(|_| BAD)
}
struct Slot {
    start: Timestamp,
    end: Timestamp,
}
fn quote(raw: &Value, slots: &[Slot], zone: &TimeZone) -> Result<i128> {
    let obj = raw.as_object().ok_or(BAD)?;
    if slots.is_empty()
        || obj.keys().any(|k| {
            !matches!(
                k.as_str(),
                "mode" | "rate" | "pause" | "units" | "max_units" | "breaks"
            )
        })
    {
        return Err(BAD);
    }
    let rate = amount(&raw["rate"])?;
    let mode = match raw["mode"].as_str() {
        Some("per_day") => Mode::PerDay,
        Some("per_hour") => Mode::PerHour,
        Some("per_teaching_unit") => Mode::PerTeachingUnit,
        _ => return Err(BAD),
    };
    let pause_minutes = obj
        .get("pause")
        .map(|v| v.as_u64().and_then(|n| u16::try_from(n).ok()).ok_or(BAD))
        .transpose()?;
    let sessions = slots
        .iter()
        .map(|s| window(zone, s.start, s.end))
        .collect::<Result<Vec<_>>>()?;
    let breaks = if let Some(b) = obj.get("breaks") {
        let mut windows = vec![Vec::new(); slots.len()];
        for w in b.as_array().ok_or(BAD)? {
            if !w.is_object() {
                return Err(BAD);
            }
            let entry: Break = serde_json::from_value(w.clone()).map_err(|_| BAD)?;
            let slot = slots.get(entry.index).ok_or(BAD)?;
            let date = zone.to_datetime(slot.start).date();
            let from = local(date, &entry.start, zone)?;
            let to = local(date, &entry.end, zone)?;
            if zone.to_offset(from) != zone.to_offset(to) {
                return Err(BAD);
            }
            let list = &mut windows[entry.index];
            if list.len() == 12 {
                return Err(BAD);
            }
            list.push(BreakWindow {
                start_micros: from.as_microsecond(),
                end_micros: to.as_microsecond(),
            });
        }
        for list in &mut windows {
            list.sort_unstable_by_key(|w| w.start_micros);
        }
        Some(windows)
    } else {
        None
    };
    let hundredths = |name: &str| {
        obj.get(name)
            .map(units)
            .transpose()
            .map(|v| v.map(|n| n as i64))
    };
    let price = calculate(PriceInput {
        mode,
        rate_cents: rate as i64,
        sessions: &sessions,
        units_hundredths: hundredths("units")?,
        max_units_hundredths: hundredths("max_units")?,
        pause_minutes,
        breaks: breaks.as_deref(),
    })
    .map_err(|_| BAD)?;
    Ok(price.total_cents.into())
}

pub(super) async fn read(db: &mut PgConnection, id: &str) -> Result<Value> {
    let r=sqlx::query("select company_internal,currency,amount::text,calculation::text from private.pricing_internal where id=$1::text::uuid")
        .bind(id).fetch_optional(db).await?.ok_or(ReadError::Denied)?;
    if !r.try_get::<bool, _>("company_internal")? {
        return Ok(Value::Null);
    }
    let amount = r
        .try_get::<Option<&str>, _>("amount")?
        .map(|s| money(cents(s)?.into()))
        .transpose()?;
    Ok(
        json!({"amount":amount,"currency":text(&r,"currency")?,"calculation":r.try_get::<Option<&str>,_>("calculation")?.map(parse).transpose()?}),
    )
}

#[derive(Default)]
struct Writes {
    ids: Vec<String>,
    amounts: Vec<String>,
    plans: Vec<Option<String>>,
    expected: Vec<Option<String>>,
}
impl Writes {
    fn add(&mut self, id: String, c: Change) {
        self.ids.push(id);
        self.amounts
            .push(format!("{}.{:02}", c.amount / 100, c.amount % 100));
        self.expected
            .push(c.expected.map(|n| format!("{}.{:02}", n / 100, n % 100)));
        self.plans.push(c.calculation.map(|p| p.to_string()));
    }
    async fn persist(&self, db: &mut PgConnection, insert: bool) -> Result<()> {
        if self.ids.is_empty() {
            return Ok(());
        }
        let sql = if insert {
            "insert into private.price_revenue(job_id,amount,calculation,updated_at)
             select id::uuid,price::numeric,plan::jsonb,$5::text::timestamptz from unnest($1::text[],$2::text[],$3::text[],$4::text[]) as x(id,price,plan,expected)
             where expected is null order by id"
        } else {
            "update private.price_revenue r set amount=x.price::numeric,calculation=x.plan::jsonb,updated_at=$5::text::timestamptz
             from unnest($1::text[],$2::text[],$3::text[],$4::text[]) as x(id,price,plan,expected)
             where r.job_id=x.id::uuid and r.amount=x.expected::numeric"
        };
        let result = sqlx::query(sql)
            .bind(&self.ids)
            .bind(&self.amounts)
            .bind(&self.plans)
            .bind(&self.expected)
            .bind(Timestamp::now().to_string())
            .execute(db)
            .await?;
        if result.rows_affected() != self.ids.len() as u64 {
            return Err(ReadError::Conflict);
        }
        Ok(())
    }
}

pub(super) async fn save(db: &mut PgConnection, batch: Batch) -> Result<Value> {
    let mut changes = batch.changes()?;
    let ids = changes.keys().cloned().collect::<Vec<_>>();
    let rows=sqlx::query("select id::text,company_internal,confirmed,time_zone,amount::text,calculation::text from private.pricing_internal
        where id=any($1::text[]::uuid[]) order by id").bind(&ids).fetch_all(&mut *db).await?;
    if rows.len() != ids.len() {
        return Err(ReadError::Denied);
    }
    let scheduled = changes
        .iter()
        .filter(|(_, v)| v.calculation.is_some())
        .map(|(id, _)| id.clone())
        .collect::<Vec<_>>();
    let mut slots = BTreeMap::<String, Vec<Slot>>::new();
    if !scheduled.is_empty() {
        let data = bounded(
            sqlx::query(
                "select job_id::text,starts_at::text,ends_at::text from private.pricing_slots
            where job_id=any($1::text[]::uuid[]) order by job_id,starts_at,id limit $2",
            )
            .bind(scheduled)
            .bind(LIMIT)
            .fetch_all(&mut *db)
            .await?,
        )?;
        for r in data {
            slots.entry(r.try_get("job_id")?).or_default().push(Slot {
                start: stamp(text(&r, "starts_at")?)?,
                end: stamp(text(&r, "ends_at")?)?,
            });
        }
    }
    let (mut new, mut updates) = (Writes::default(), Writes::default());
    for r in rows {
        if !r.try_get::<bool, _>("company_internal")? || !r.try_get::<bool, _>("confirmed")? {
            return Err(BAD);
        }
        let id: String = r.try_get("id")?;
        let c = changes.remove(&id).ok_or(INVALID)?;
        let existing = r
            .try_get::<Option<&str>, _>("amount")?
            .map(cents)
            .transpose()?
            .map(i128::from);
        let previous = r
            .try_get::<Option<&str>, _>("calculation")?
            .map(parse)
            .transpose()?;
        if existing == Some(c.amount) && (c.expected.is_none() || previous == c.calculation) {
            continue;
        }
        if existing != c.expected {
            return Err(ReadError::Conflict);
        }
        if let Some(basis) = &c.calculation {
            let zone = TimeZone::get(text(&r, "time_zone")?).map_err(|_| INVALID)?;
            if quote(basis, slots.get(&id).ok_or(BAD)?, &zone)? != c.amount {
                return Err(BAD);
            }
        }
        if existing.is_some() {
            updates.add(id, c)
        } else {
            new.add(id, c)
        }
    }
    new.persist(db, true).await?;
    updates.persist(db, false).await?;
    let ids = new
        .ids
        .into_iter()
        .chain(updates.ids)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if !ids.is_empty() {
        let audit=sqlx::query("insert into private.price_audit(actor_id,action,resource_id,details)
            select auth.uid(),'finance.internal_course_price_saved',id::uuid,'{}'::jsonb from unnest($1::text[]) as t(id)")
            .bind(&ids).execute(db).await?;
        if audit.rows_affected() != ids.len() as u64 {
            return Err(INVALID);
        }
    }
    Ok(json!(ids.len()))
}
