//! Internal planning splits do not create an invoice or mutate a signed claim.
mod dao;
use super::{
    BAD, INVALID, ReadError, Result, bounded, cents, money, parse, parse_uuid_bytes, text,
};
use crate::invoice_repository::{commission::window, period::stamp};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use luminovia_domain::teaching_price::{BreakWindow, Mode, PriceInput, calculate};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveInternalCoursePricesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Batch {
    #[cfg_attr(feature = "ts-bindings", ts(type = "Array<InternalCoursePriceChange>"))]
    p_prices: Vec<Value>,
}
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "InternalCoursePriceChange"))]
pub(crate) struct Change {
    job_id: String,
    #[cfg_attr(feature = "ts-bindings", ts(type = "number"))]
    amount: i128,
    #[cfg_attr(feature = "ts-bindings", ts(type = "number | null"))]
    expected: Option<i128>,
    #[cfg_attr(
        feature = "ts-bindings",
        ts(type = "{ [key: string]: JsonValue }", optional)
    )]
    calculation: Option<Value>,
    #[cfg_attr(
        feature = "ts-bindings",
        ts(type = "{ [key: string]: JsonValue }", optional)
    )]
    fee: Option<Value>,
    #[cfg_attr(
        feature = "ts-bindings",
        ts(type = "{ [key: string]: JsonValue } | null", optional)
    )]
    expected_fee: Option<Value>,
}
fn decimal(raw: &Value, max: i128) -> Result<i128> {
    let n =
        luminovia_domain::dashboard::cents(raw.as_number().ok_or(BAD)?).map_err(|_| BAD)? as i128;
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
            if v.as_object().ok_or(BAD)?.keys().any(|k| {
                !matches!(
                    k.as_str(),
                    "job_id" | "amount" | "expected" | "calculation" | "fee" | "expected_fee"
                )
            }) {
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
            if v.get("fee").is_some() != v.get("expected_fee").is_some()
                || v.get("fee").is_some_and(Value::is_null)
            {
                return Err(BAD);
            }
            let change = Change {
                job_id: id.clone(),
                fee: v.get("fee").map(normalize_fee).transpose()?,
                expected_fee: v.get("expected_fee").map(normalize_fee).transpose()?,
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
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "InternalCoursePriceBreak"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Break {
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

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum FeeMode {
    FixedTotal,
    Percentage,
    PerDay,
    PerHour,
    PerTeachingUnit,
}

fn nonnegative(v: &Value) -> Result<i128> {
    let n = luminovia_domain::dashboard::cents(v.as_number().ok_or(BAD)?).map_err(|_| BAD)?;
    (0..=100_000_000)
        .contains(&n)
        .then_some(i128::from(n))
        .ok_or(BAD)
}

fn normalize_fee(v: &Value) -> Result<Value> {
    if v.is_null() {
        return Ok(Value::Null);
    }
    if v.as_object().ok_or(BAD)?.len() != 3 {
        return Err(BAD);
    }
    let mode: FeeMode = serde_json::from_value(v["mode"].clone()).map_err(|_| BAD)?;
    let rate = nonnegative(&v["rate"])?;
    if mode == FeeMode::Percentage && rate > 10_000 {
        return Err(BAD);
    }
    Ok(json!({"mode":v["mode"],"rate":money(rate)?,"total":money(nonnegative(&v["total"])?)?}))
}

fn split(mut plan: Option<Value>) -> (Option<Value>, Value) {
    let fee = plan
        .as_mut()
        .and_then(Value::as_object_mut)
        .and_then(|v| v.remove("fee"))
        .unwrap_or(Value::Null);
    (
        plan.filter(|v| v.as_object().is_none_or(|o| !o.is_empty())),
        fee,
    )
}

fn checked_plan(
    change: &Change,
    previous: Option<Value>,
    slots: &[Slot],
    zone: &TimeZone,
) -> Result<Option<Value>> {
    let (_, old_fee) = split(previous);
    let mut plan = change.calculation.clone();
    if let Some(basis) = &plan
        && quote(basis, slots, zone)? != change.amount
    {
        return Err(BAD);
    }
    if let Some(expected) = &change.expected_fee
        && *expected != normalize_fee(&old_fee)?
    {
        return Err(ReadError::Conflict);
    }
    let fee = change.fee.as_ref().unwrap_or(&old_fee);
    if fee.is_null() {
        return Ok(plan);
    }
    let mode: FeeMode = serde_json::from_value(fee["mode"].clone()).map_err(|_| BAD)?;
    let rate = nonnegative(&fee["rate"])?;
    let total = match mode {
        FeeMode::FixedTotal => rate,
        FeeMode::Percentage => i128::from(
            luminovia_domain::teaching_price::round_positive_half_up(change.amount * rate, 10000)
                .map_err(|_| BAD)?,
        ),
        _ if rate == 0 => 0,
        _ => {
            let mut basis = json!({"mode":fee["mode"],"rate":fee["rate"]});
            if let Some(customer) = &plan {
                for key in ["units", "max_units", "breaks", "pause"] {
                    if mode != FeeMode::PerDay
                        && (mode == FeeMode::PerTeachingUnit || matches!(key, "breaks" | "pause"))
                        && let Some(v) = customer.get(key)
                    {
                        basis[key] = v.clone();
                    }
                }
            }
            quote(&basis, slots, zone)?
        }
    };
    if total > change.amount || nonnegative(&fee["total"])? != total {
        return Err(BAD);
    }
    plan.get_or_insert_with(|| json!({}))["fee"] = fee.clone();
    Ok(plan)
}
pub(super) async fn read(db: &mut PgConnection, id: &str) -> Result<Value> {
    let r = crate::invoice_repository::projection_dao::pricing_internal_for_id(id)
        .row_optional(db)
        .await?
        .ok_or(ReadError::Denied)?;
    if !r.try_get::<bool, _>("company_internal")? {
        return Ok(Value::Null);
    }
    let amount = r
        .try_get::<Option<&str>, _>("amount")?
        .map(|s| money(cents(s)?.into()))
        .transpose()?;
    let (calculation, fee) = split(
        r.try_get::<Option<&str>, _>("calculation")?
            .map(parse)
            .transpose()?,
    );
    Ok(json!({"amount":amount,"currency":text(&r,"currency")?,"calculation":calculation,"fee":fee}))
}

#[derive(Default)]
struct Writes {
    ids: Vec<String>,
    amounts: Vec<String>,
    plans: Vec<Option<String>>,
    expected: Vec<Option<String>>,
    previous: Vec<Option<String>>,
}
impl Writes {
    fn add(&mut self, c: Change, previous: Option<Value>) {
        self.previous.push(previous.map(|v| v.to_string()));
        self.ids.push(c.job_id);
        self.amounts
            .push(format!("{}.{:02}", c.amount / 100, c.amount % 100));
        self.expected
            .push(c.expected.map(|n| format!("{}.{:02}", n / 100, n % 100)));
        self.plans.push(c.calculation.map(|p| p.to_string()));
    }
}

pub(super) async fn save(db: &mut PgConnection, batch: Batch) -> Result<Value> {
    let mut changes = batch.changes()?;
    let ids = changes.keys().cloned().collect::<Vec<_>>();
    let rows = crate::invoice_repository::projection_dao::pricing_internal_for_many_id(&ids)
        .row_all(&mut *db)
        .await?;
    if rows.len() != ids.len() {
        return Err(ReadError::Denied);
    }
    let scheduled = changes
        .iter()
        .filter(|(_, v)| {
            v.calculation.is_some()
                || v.fee.as_ref().map_or(v.expected.is_some(), |f| {
                    !matches!(f["mode"].as_str(), Some("fixed_total" | "percentage"))
                })
        })
        .map(|(id, _)| id.clone())
        .collect::<Vec<_>>();
    let mut slots = BTreeMap::<String, Vec<Slot>>::new();
    if !scheduled.is_empty() {
        let data = bounded(
            crate::invoice_repository::projection_dao::pricing_slots_bounded_by_job_id_details(
                &scheduled,
            )
            .row_all(&mut *db)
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
        let mut c = changes.remove(&id).ok_or(INVALID)?;
        let existing = r
            .try_get::<Option<&str>, _>("amount")?
            .map(cents)
            .transpose()?
            .map(i128::from);
        let previous = r
            .try_get::<Option<&str>, _>("calculation")?
            .map(parse)
            .transpose()?;
        if existing == Some(c.amount) && c.expected.is_none() && c.fee.is_none() {
            continue;
        }
        if existing != c.expected {
            return Err(ReadError::Conflict);
        }
        let zone = TimeZone::get(text(&r, "time_zone")?).map_err(|_| INVALID)?;
        c.calculation = checked_plan(
            &c,
            previous.clone(),
            slots.get(&id).map(Vec::as_slice).unwrap_or_default(),
            &zone,
        )?;
        // The stored fee belongs to the whole job. Never charge the same
        // fee to two confirmed lecturers.
        if r.try_get::<bool, _>("multiple_claims")?
            && c.calculation
                .as_ref()
                .is_some_and(|p| p["fee"]["total"].as_f64().unwrap_or_default() > 0.0)
        {
            return Err(BAD);
        }
        if existing == Some(c.amount) && previous == c.calculation {
            continue;
        }
        if existing.is_some() {
            updates.add(c, previous)
        } else {
            new.add(c, previous)
        }
    }
    let ids = dao::persist(db, new, true)
        .await?
        .into_iter()
        .chain(dao::persist(db, updates, false).await?)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if !ids.is_empty() {
        let audit =
            crate::invoice_repository::journal_dao::price_audit_finance_internal_course_price_saved(db,&ids)
                .await?;
        if audit.rows_affected() != ids.len() as u64 {
            return Err(INVALID);
        }
    }
    Ok(json!(ids.len()))
}

#[cfg(test)]
mod fee_tests {
    use super::*;
    fn change(mode: &str, rate: f64, total: f64) -> Change {
        Change {
            job_id: String::new(),
            amount: 60000,
            expected: None,
            calculation: None,
            fee: Some(normalize_fee(&json!({"mode":mode,"rate":rate,"total":total})).unwrap()),
            expected_fee: Some(Value::Null),
        }
    }
    #[test]
    fn fee_only_edits_round_trip_and_reject_stale_or_inflated_totals() {
        let zone = &TimeZone::UTC;
        let mut c = change("percentage", 50., 300.);
        let saved = checked_plan(&c, None, &[], zone).unwrap();
        assert_eq!(split(saved.clone()), (None, c.fee.clone().unwrap()));
        assert!(matches!(
            checked_plan(&c, saved, &[], zone),
            Err(ReadError::Conflict)
        ));
        c.amount = 60001;
        assert!(checked_plan(&c, None, &[], zone).is_err());
        c.fee = change("percentage", 50., 300.01).fee;
        assert!(checked_plan(&c, None, &[], zone).is_ok());
        assert!(checked_plan(&change("fixed_total", 601., 601.), None, &[], zone).is_err());
        assert!(checked_plan(&change("fixed_total", 0., 0.), None, &[], zone).is_ok());
    }
    #[test]
    fn independent_fee_basis_uses_saved_schedule() {
        let slots = [Slot {
            start: "2027-01-02T08:00:00Z".parse().unwrap(),
            end: "2027-01-02T11:00:00Z".parse().unwrap(),
        }];
        for (mode, total) in [
            ("per_day", 50.),
            ("per_hour", 150.),
            ("per_teaching_unit", 200.),
        ] {
            let c = change(mode, 50., total);
            assert!(
                checked_plan(&c, None, &slots, &TimeZone::UTC).is_ok(),
                "{mode}"
            );
        }
    }
}
