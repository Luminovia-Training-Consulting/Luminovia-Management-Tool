//! Commercial rules run on integer cents and rational units. A rounded
//! display quantity must never be used to calculate the invoice amount.
use super::{ReadError, Result, money, parse_uuid_bytes};
use crate::{
    invoice_repository::commission::window,
    platform_split::components::{self, Allocation, Amounts, Basis, Component, Slot},
};
use jiff::{Timestamp, tz::TimeZone};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const BAD: ReadError = ReadError::BadRequest;
const MAX: i128 = 999_999_999_999;
const MINUTE: i128 = 60_000_000;
pub(super) fn decimal(s: &str, scale: u32) -> Result<i128> {
    let (a, b) = match s.split_once('.') {
        Some((_, "")) => return Err(BAD),
        Some(pair) => pair,
        None => (s, ""),
    };
    if a.is_empty()
        || a.len() > 10
        || b.len() > scale as usize
        || !a.bytes().chain(b.bytes()).all(|n| n.is_ascii_digit())
    {
        return Err(BAD);
    }
    let whole = a.parse::<i128>().map_err(|_| BAD)?;
    let fraction = if b.is_empty() {
        0
    } else {
        b.parse::<i128>().map_err(|_| BAD)?
    };
    Ok(whole * 10i128.pow(scale) + fraction * 10i128.pow(scale - b.len() as u32))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Configuration {
    unit_minutes: u16,
    components: Vec<Value>,
}

struct Line<'a> {
    raw: &'a Value,
    basis: &'a str,
    onsite: bool,
    treatment: &'a str,
    customer: i128,
    agreed: i128,
    quantity: i128,
    overrides: Option<BTreeMap<&'a str, i128>>,
}
fn text<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v.get(k).and_then(Value::as_str).ok_or(BAD)
}
fn line(v: &Value) -> Result<Line<'_>> {
    if v.as_object().ok_or(BAD)?.keys().any(|k| {
        !matches!(
            k.as_str(),
            "kind"
                | "label"
                | "basis"
                | "treatment"
                | "customer_rate"
                | "agreed_rate"
                | "quantity"
                | "reason"
                | "session_rates"
        )
    }) {
        return Err(BAD);
    }
    let kind = text(v, "kind")?;
    let onsite = kind == "on_site";
    let basis = text(v, "basis")?;
    let label = text(v, "label")?;
    let reason = text(v, "reason")?;
    let treatment = text(v, "treatment")?;
    if !matches!(
        kind,
        "on_site"
            | "travel"
            | "mileage"
            | "accommodation"
            | "preparation"
            | "examination"
            | "assessment"
            | "materials"
            | "administration"
            | "paid_travel_time"
            | "cancellation"
            | "other"
    ) || !matches!(
        basis,
        "course"
            | "assignment"
            | "session"
            | "teaching_day"
            | "teaching_hour"
            | "teaching_unit"
            | "physical_day"
            | "physical_session"
            | "kilometre"
            | "night"
            | "fixed_total"
            | "agreed_quantity"
    ) || (onsite
        && !matches!(
            basis,
            "physical_day" | "physical_session" | "assignment" | "fixed_total"
        ))
        || label.chars().count() > 160
        || reason.chars().count() > 500
        || (kind == "other" && label.trim().is_empty())
    {
        return Err(BAD);
    }
    let customer = decimal(text(v, "customer_rate")?, 2)?;
    let agreed = match treatment {
        "custom" | "fixed_platform" if !reason.trim().is_empty() => {
            decimal(text(v, "agreed_rate")?, 2)?
        }
        "commission" | "pass_through" if v.get("agreed_rate").is_none() => 0,
        _ => return Err(BAD),
    };
    if agreed > customer {
        return Err(BAD);
    }
    let quantity = if matches!(basis, "kilometre" | "night" | "agreed_quantity") {
        let q = decimal(text(v, "quantity")?, 3)?;
        if reason.trim().is_empty()
            || !(1..=100_000_000).contains(&q)
            || (basis == "night" && q % 1000 != 0)
        {
            return Err(BAD);
        }
        q
    } else if v.get("quantity").is_some() {
        return Err(BAD);
    } else {
        1000
    };
    let overrides = if let Some(rates) = v.get("session_rates") {
        if !onsite
            || basis != "physical_session"
            || !matches!(treatment, "commission" | "pass_through")
            || reason.trim().is_empty()
        {
            return Err(BAD);
        }
        let mut map = BTreeMap::new();
        for (id, rate) in rates.as_object().ok_or(BAD)? {
            parse_uuid_bytes(id).map_err(|_| BAD)?;
            if id.bytes().any(|c| c.is_ascii_uppercase()) {
                return Err(BAD);
            }
            map.insert(id.as_str(), decimal(rate.as_str().ok_or(BAD)?, 2)?);
        }
        Some(map)
    } else {
        None
    };
    Ok(Line {
        raw: v,
        basis,
        onsite,
        treatment,
        customer,
        agreed,
        quantity,
        overrides,
    })
}

fn config(raw: &Value) -> Result<Configuration> {
    if !raw.is_object() {
        return Err(BAD);
    }
    let c: Configuration = serde_json::from_value(raw.clone()).map_err(|_| BAD)?;
    if !(1..=1440).contains(&c.unit_minutes) || c.components.len() > 24 {
        return Err(BAD);
    }
    Ok(c)
}
fn lines(c: &Configuration) -> Result<Vec<Line<'_>>> {
    let rows = c.components.iter().map(line).collect::<Result<Vec<_>>>()?;
    if rows.iter().filter(|l| l.onsite).count() > 1 {
        return Err(BAD);
    }
    Ok(rows)
}
pub(super) fn preset(raw: &Value) -> Result<()> {
    if lines(&config(raw)?)?.iter().any(|l| l.overrides.is_some()) {
        return Err(BAD);
    }
    Ok(())
}

pub(super) struct Terms<'a> {
    pub currency: &'a str,
    pub zone: &'a str,
    pub capacity: i32,
    pub gross: i128,
    pub net: i128,
    pub slots: &'a [Value],
}

pub(super) fn round(n: i128, d: i128) -> i128 {
    (n + d / 2) / d
}

pub(super) fn calculate(t: &Terms<'_>, plan: &Value) -> Result<Option<Value>> {
    if plan
        .as_object()
        .ok_or(BAD)?
        .keys()
        .any(|k| k != "configuration" && k != "unpaid_breaks")
    {
        return Err(BAD);
    }
    if !(0..=MAX).contains(&t.gross) || !(0..=t.gross).contains(&t.net) {
        return Err(ReadError::Invalid);
    }
    let c = config(&plan["configuration"])?;
    let zone = TimeZone::get(t.zone).map_err(|_| ReadError::Invalid)?;
    let empty = json!({});
    let breaks = plan
        .get("unpaid_breaks")
        .unwrap_or(&empty)
        .as_object()
        .ok_or(BAD)?;
    let mut ids = BTreeMap::new();
    let mut slots = Vec::with_capacity(t.slots.len());
    for slot in t.slots {
        let id = text(slot, "id")?;
        ids.insert(id, slots.len());
        let start = text(slot, "starts_at")?
            .parse::<Timestamp>()
            .map_err(|_| BAD)?;
        let end = text(slot, "ends_at")?
            .parse::<Timestamp>()
            .map_err(|_| BAD)?;
        if zone
            .to_datetime(start)
            .date()
            .duration_until(zone.to_datetime(end).date())
            .as_secs()
            > 366 * 86400
        {
            return Err(BAD);
        }
        let unpaid_minutes = match breaks.get(id) {
            None => 0,
            Some(Value::String(s)) if s.len() <= 6 => {
                u32::try_from(decimal(s, 0)?).map_err(|_| BAD)?
            }
            Some(v) => v.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or(BAD)?,
        };
        slots.push(Slot {
            time: window(&zone, start, end)?,
            physical: slot["physical"].as_bool().ok_or(BAD)?,
            unpaid_minutes,
        });
    }
    if breaks.keys().any(|k| !ids.contains_key(k.as_str())) {
        return Err(BAD);
    }
    let rows = lines(&c)?;
    let overrides = rows
        .iter()
        .map(|l| {
            l.overrides
                .iter()
                .flatten()
                .map(|(key, rate)| Ok((*ids.get(key).ok_or(BAD)?, *rate as i64)))
                .collect::<Result<Vec<_>>>()
        })
        .collect::<Result<Vec<_>>>()?;
    let items = rows
        .iter()
        .zip(&overrides)
        .map(|(l, rates)| {
            let basis = match l.basis {
                "course" => Basis::Course,
                "session" => Basis::Session,
                "teaching_day" => Basis::Day,
                "teaching_hour" => Basis::Hour,
                "teaching_unit" => Basis::Unit,
                "physical_day" => Basis::PhysicalDay,
                "physical_session" => Basis::PhysicalSession,
                "kilometre" | "agreed_quantity" => Basis::Thousandths(l.quantity as u32),
                "night" => Basis::Nights((l.quantity / 1000) as u32),
                "assignment" | "fixed_total" => Basis::Once,
                _ => return Err(BAD),
            };
            let allocation = match l.treatment {
                "pass_through" => Allocation::PassThrough,
                "commission" => Allocation::Commission,
                "custom" => Allocation::Lecturer(l.agreed as i64),
                "fixed_platform" => Allocation::Platform(l.agreed as i64),
                _ => return Err(BAD),
            };
            Ok(Component {
                basis,
                allocation,
                customer_rate: l.customer as i64,
                on_site: l.onsite,
                overrides: rates,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let quote = components::calculate(
        Amounts {
            customer: t.gross as i64,
            lecturer: t.net as i64,
        },
        t.capacity.try_into().map_err(|_| BAD)?,
        c.unit_minutes,
        &slots,
        &items,
    )
    .map_err(|_| BAD)?;
    if rows.is_empty() {
        return Ok(None);
    }
    let mut output = Vec::new();
    for ((line, n), amount) in rows.iter().zip(quote.millionths).zip(quote.lines) {
        let mut v = line.raw.clone();
        v["units"] = json!(n as f64 / 1_000_000.);
        v["customer_amount"] = money(amount.customer.into())?;
        v["lecturer_amount"] = money(amount.lecturer.into())?;
        v["platform_amount"] = money(amount.platform().into())?;
        output.push(v);
    }
    Ok(Some(
        json!({"components":output,"base_customer":money(t.gross)?,"base_lecturer":money(t.net)?,
        "customer_total":money(quote.total.customer.into())?,"lecturer_total":money(quote.total.lecturer.into())?,
        "platform_total":money(quote.total.platform().into())?,
        "paid_teaching_minutes":quote.paid_micros as f64/MINUTE as f64,"teaching_days":quote.teaching_days,
        "physical_days":quote.physical_days,"currency":t.currency}),
    ))
}

pub(super) fn validate(raw: &Value) -> Result<()> {
    lines(&config(raw)?)?;
    Ok(())
}
