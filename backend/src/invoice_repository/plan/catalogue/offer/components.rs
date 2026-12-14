use super::*;
use crate::invoice_repository::pricing;
fn span(item: &Value, strict: bool) -> Result<(i64, i64)> {
    let t = |k: &str| -> Result<i64> {
        Ok(import_orders::package::instant(&item[k], strict)?
            .parse::<Timestamp>()
            .map_err(|_| BAD)?
            .as_microsecond())
    };
    Ok((t("starts_at")?, t("ends_at")?))
}
pub(super) fn total(x: &Value, schedule: &Value, plan: &Value) -> Result<Value> {
    if plan.is_null() || x.get("total_amount").is_some() {
        return import_orders::offer::total(x, schedule);
    }
    let breaks = plan["unpaid_breaks"].as_array().ok_or(BAD)?;
    if breaks.len() > 60 {
        return Err(BAD);
    }
    let mut remaining = exchange::schedule(&schedule["sessions"], true)?;
    let mut elapsed: i128 = remaining
        .iter()
        .map(|(a, b)| i128::from(*b) - i128::from(*a))
        .sum();
    for b in breaks {
        let slot = span(b, true)?;
        let i = remaining.iter().position(|s| s == &slot).ok_or(BAD)?;
        remaining.swap_remove(i);
        let pause = i128::from(b["minutes"].as_u64().ok_or(BAD)?) * 60_000_000;
        if pause > i128::from(slot.1) - i128::from(slot.0) {
            return Err(BAD);
        }
        elapsed -= pause;
    }
    let unit = match x["rate_unit"].as_str() {
        Some("per_day") => return import_orders::offer::total(x, schedule),
        Some("per_hour") => 60,
        Some("per_teaching_unit") => plan["configuration"]["unit_minutes"].as_i64().ok_or(BAD)?,
        _ => return Err(BAD),
    };
    if elapsed <= 0 || !(1..=1440).contains(&unit) {
        return Err(BAD);
    }
    let cents = crate::dashboard::cents(x["amount"].as_number().ok_or(BAD)?).map_err(|_| BAD)?;
    if !(1..=999_999_999_999).contains(&cents) {
        return Err(BAD);
    }
    let denom = i128::from(unit) * 60_000_000;
    let amount = (i128::from(cents) * elapsed + denom / 2) / denom;
    if !(1..=999_999_999_999).contains(&amount) {
        return Err(BAD);
    }
    pricing::money(amount)
}
fn intervals(raw: &Value, slots: &[Value], kind: &str) -> Result<Value> {
    let list = raw.as_array().ok_or(BAD)?;
    if list.len() > 60 {
        return Err(BAD);
    }
    let mut map = json!({});
    for item in list {
        let times = span(item, false)?;
        let slot = slots
            .iter()
            .find(|s| span(s, false).ok() == Some(times))
            .ok_or(BAD)?;
        let id = slot["id"].as_str().ok_or(BAD)?;
        if map.get(id).is_some() {
            return Err(BAD);
        }
        map[id] = match kind {
            "physical" if slot["physical"] == true => {
                keys(item, "starts_at ends_at")?;
                json!(true)
            }
            "minutes" if item[kind].as_u64().is_some_and(|n| n < 1_000_000) => {
                keys(item, "starts_at ends_at minutes")?;
                item[kind].clone()
            }
            "rate" if item[kind].is_string() => {
                keys(item, "starts_at ends_at rate")?;
                item[kind].clone()
            }
            _ => return Err(BAD),
        }
    }
    Ok(map)
}
pub(super) async fn save(db: &mut PgConnection, job: &str, plan: &Value) -> Result<()> {
    if plan.is_null() {
        return Ok(());
    }
    if !sqlx::query_scalar::<_, bool>("select allowed from private.pricing_writer")
        .fetch_one(&mut *db)
        .await?
    {
        return Err(DENIED);
    }
    let (version, onsite): (i32, bool) = sqlx::query_as(
        "select terms_version,delivery_type='onsite' from private.plan_cat_job where commissioned",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(BAD)?;
    let slots = pricing::schedule(db, job, onsite).await?;
    keys(plan, "configuration unpaid_breaks physical_sessions")?;
    let mut cfg = plan["configuration"].clone();
    keys(&cfg, "unit_minutes components")?;
    let components = cfg["components"].as_array_mut().ok_or(BAD)?;
    if !(1..=24).contains(&components.len()) {
        return Err(BAD);
    }
    for item in components {
        if !item.is_object() {
            return Err(BAD);
        }
        if let Some(rates) = item.get_mut("session_rates") {
            *rates = intervals(rates, &slots, "rate")?;
        }
    }
    let unpaid = intervals(&plan["unpaid_breaks"], &slots, "minutes")?;
    let physical = intervals(&plan["physical_sessions"], &slots, "physical")?;
    if physical.as_object().ok_or(BAD)?.len()
        != slots.iter().filter(|s| s["physical"] == true).count()
    {
        return Err(BAD);
    }
    let args = json!({"p_job_id":job,"p_action":"save","p_expected_version":version,"p_payload":{"configuration":cfg,"unpaid_breaks":unpaid}});
    sqlx::query("select set_config('request.path','/rpc/training_offer_compensation',true)")
        .execute(&mut *db)
        .await?;
    let result = pricing::offer(db, serde_json::from_value(args).map_err(|_| BAD)?).await?;
    sqlx::query("select set_config('request.path','/rpc/platform_json_plan',true)")
        .execute(&mut *db)
        .await?;
    if result.is_null() {
        return Err(DENIED);
    }
    Ok(())
}
