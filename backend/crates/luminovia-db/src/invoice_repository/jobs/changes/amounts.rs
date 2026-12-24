use super::*;
use crate::invoice_repository::{commission::window, exchange::schedule};
use jiff::tz::TimeZone;
use luminovia_domain::{
    dashboard::{cents, money},
    platform_split::Schedule,
};
pub(super) fn amount(v: &Value) -> Result<i64> {
    cents(v.as_number().ok_or(BAD)?).map_err(|_| BAD)
}
pub(super) fn cash(value: i64) -> Result<Value> {
    money(value).map(Value::Number).map_err(|_| INVALID)
}
pub(super) fn changed(old: &Value, new: &Value) -> Result<bool> {
    Ok(old["rate_unit"] != new["rate_unit"]
        || amount(&old["amount"])? != amount(&new["amount"])?
        || amount(&old["total_amount"])? != amount(&new["total_amount"])?)
}
pub(super) fn total(original: &Value, target: &Value) -> Result<i64> {
    let total = amount(&original["total_amount"])?;
    let unit = original["rate_unit"].as_str().ok_or(INVALID)?;
    if unit == "fixed_total" {
        return Ok(total);
    }
    let zone = original["time_zone"].as_str().ok_or(INVALID)?;
    let rate = i128::from(amount(&original["amount"])?);
    let nominal = |v: &Value| -> Result<i128> {
        let (qty, d) = quantity(v, zone, unit)?;
        Ok((qty * rate + d / 2) / d)
    };
    // Keep the agreed difference from list price, including historical premiums.
    i64::try_from(i128::from(total) - nominal(&original["sessions"])? + nominal(target)?)
        .map_err(|_| BAD)
}

pub(super) fn quantity(v: &Value, zone: &str, unit: &str) -> Result<(i128, i128)> {
    if unit == "fixed_total" {
        return Ok((0, 1));
    }
    let zone = TimeZone::get(zone).map_err(|_| INVALID)?;
    let slots = schedule(v, true)?
        .into_iter()
        .map(|(a, b)| {
            window(
                &zone,
                Timestamp::from_microsecond(a).map_err(|_| BAD)?,
                Timestamp::from_microsecond(b).map_err(|_| BAD)?,
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let plan = Schedule::from_sessions(&slots).map_err(|_| BAD)?;
    let (qty, d) = match unit {
        "per_hour" => (i128::from(plan.elapsed_micros), 3_600_000_000i128),
        "per_teaching_unit" => (i128::from(plan.elapsed_micros), 2_700_000_000),
        "per_day" => (i128::from(plan.teaching_days), 1),
        _ => return Err(INVALID),
    };
    Ok((qty, d))
}
