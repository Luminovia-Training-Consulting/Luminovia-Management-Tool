use super::super::{commission::window, pricing::money};
use super::*;
use crate::platform_split::Schedule;
use jiff::{Timestamp, tz::TimeZone};
use package::{instant, keys, location, topics};

pub(in crate::invoice_repository) fn total(price: &Value, run: &Value) -> Result<Value> {
    if let Some(value) = price.get("total_amount") {
        if !value.is_number() {
            return Err(BAD);
        }
        return Ok(value.clone());
    }
    let cents =
        crate::dashboard::cents(price["amount"].as_number().ok_or(BAD)?).map_err(|_| BAD)?;
    if !(1..=999_999_999_999).contains(&cents) {
        return Err(BAD);
    }
    let zone = TimeZone::get(run["time_zone"].as_str().ok_or(BAD)?).map_err(|_| BAD)?;
    let slots = exchange::schedule(&run["sessions"], true)?
        .into_iter()
        .map(|(a, b)| {
            window(
                &zone,
                Timestamp::from_microsecond(a).map_err(|_| BAD)?,
                Timestamp::from_microsecond(b).map_err(|_| BAD)?,
            )
            .map_err(|_| BAD)
        })
        .collect::<Result<Vec<_>>>()?;
    let schedule = Schedule::from_sessions(&slots).map_err(|_| BAD)?;
    let (units, denom) = match price["rate_unit"].as_str() {
        Some("per_day") => (i128::from(schedule.teaching_days), 1),
        Some("per_hour") => (i128::from(schedule.elapsed_micros), 3_600_000_000),
        Some("per_teaching_unit") => (i128::from(schedule.elapsed_micros), 2_700_000_000),
        _ => return Err(BAD),
    };
    let gross = (i128::from(cents) * units + denom / 2) / denom;
    if !(1..=999_999_999_999).contains(&gross) {
        return Err(BAD);
    }
    money(gross)
}
pub(super) async fn submit(
    db: &mut PgConnection,
    company: &str,
    key: &str,
    p: &Value,
    course_topics: Vec<String>,
) -> Result<String> {
    let offer = &p["offer"];
    let run = &p["run"];
    let course = &p["course"];
    let price = &offer["pricing"];
    keys(
        offer,
        "linked_course title description location audience publication terms requires_contract claim_deadline pricing topics",
    )?;
    keys(price, "basis amount total_amount currency rate_unit")?;
    if offer["linked_course"] != false
        || offer["audience"] != "marketplace"
        || run.is_null()
        || [
            "syllabus",
            "prerequisites",
            "exam_required",
            "planning_budget",
        ]
        .iter()
        .any(|k| course.get(*k).is_some())
        || run.get("teaching_language").is_some()
        || run.get("exam_required").is_some()
        || price["basis"] != "gross"
        || !price["amount"].is_number()
        || ["title", "description"]
            .iter()
            .any(|k| offer.get(*k).is_some_and(|v| !v.is_string()))
        || offer
            .get("publication")
            .is_some_and(|v| !matches!(v.as_str(), Some("draft" | "published")))
        || offer
            .get("terms")
            .is_some_and(|v| v.as_str().is_none_or(|s| s.chars().count() > 12000))
        || offer
            .get("requires_contract")
            .is_some_and(|v| !v.is_boolean())
    {
        return Err(BAD);
    }
    if let Some(v) = offer.get("location") {
        location(v)?;
    }
    let mut extras = json!({});
    for k in ["terms", "requires_contract"] {
        if let Some(v) = offer.get(k) {
            extras[k] = v.clone();
        }
    }
    if !offer["claim_deadline"].is_null() {
        extras["claim_deadline"] = json!(instant(&offer["claim_deadline"], false)?);
    }
    let ids = if offer.get("topics").is_some() {
        topics(db, offer.get("topics")).await?
    } else {
        course_topics
    };
    let payload = json!({
     "title":offer.get("title").unwrap_or(&course["title"]),
     "description":offer.get("description").or_else(||course.get("description")).and_then(Value::as_str).unwrap_or_default(),
     "location":offer.get("location").or_else(||run.get("venue")).and_then(Value::as_str).unwrap_or_default(),
     "time_zone":run["time_zone"],"delivery_type":run["delivery_type"],"sessions":run["sessions"],"topic_ids":ids,
     "gross_amount":price["amount"],"gross_total_amount":total(price,run)?,"currency":price["currency"],"rate_unit":price["rate_unit"]
    });
    let client = sqlx::query_scalar::<_, String>(
        "select md5('company-json-customer-request:'||$1::text)::uuid::text",
    )
    .bind(key)
    .fetch_one(&mut *db)
    .await?;
    let request = catalogue::import_request(
        db,
        json!({"p_organisation_id":company,"p_client_id":client,"p_payload":payload}),
    )
    .await?
    .as_str()
    .ok_or(INVALID)?
    .to_owned();
    sqlx::query("select set_config('luminovia.request_id',$1,true)")
        .bind(&request)
        .execute(&mut *db)
        .await?;
    sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_ORDER_IMPORT_OFFER)
        .bind(extras.to_string())
        .bind(&request)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(request)
}
