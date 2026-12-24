mod dao;
pub(crate) mod write;
use super::*;
use crate::invoice_repository::{records::day, settlement::decimal};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use std::collections::HashMap;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "LecturerExpenseReportInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Filters {
    p_staff: bool,
    p_from: String,
    p_through: String,
    p_state: Option<String>,
    p_currency: Option<String>,
    p_assignment: Option<String>,
    p_lecturer: Option<String>,
    p_customer: Option<String>,
    p_course: Option<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "LecturerExpenseKeyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Key {
    p_expense_id: String,
}

async fn authorize(db: &mut PgConnection, staff: bool) -> Result<(String, bool)> {
    let (finance, personal, name, split_names) = dao::actor(db).await?.ok_or(DENIED)?;
    if (staff && !finance) || (!staff && !personal) {
        return Err(DENIED);
    }
    local_context!(db, "expense_mode" => if staff { "review" } else { "own" }).await?;
    let zone = TimeZone::get(&name).map_err(|_| INVALID)?;
    Ok((
        zone.to_datetime(Timestamp::now()).date().to_string(),
        split_names,
    ))
}
pub(super) async fn options(db: &mut PgConnection, _: Empty) -> Result<Value> {
    authorize(db, false).await?;
    let claims = dao::claims(db).await?;
    if claims.is_empty() {
        return Ok(json!([]));
    }
    let ids = claims.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>();
    let mut slots = HashMap::<String, Vec<Value>>::with_capacity(ids.len());
    dao::slots(db, &ids, |row| {
        slots.entry(row.try_get(0)?).or_default().push(json!({
            "id":row.try_get::<&str,_>(1)?,"starts_at":instant(row.try_get(2)?)?
        }));
        Ok(())
    })
    .await?;
    Ok(Value::Array(claims.into_iter().map(|(key,title)|json!({"claim_id":key,"title":title,"sessions":slots.remove(&key).unwrap_or_default()})).collect()))
}
pub(super) async fn invoices(db: &mut PgConnection, p: Key) -> Result<Value> {
    authorize(db, true).await?;
    let rows: Vec<(String, String)> =
        bounded(dao::invoices(db, &id(&p.p_expense_id)?, LIMIT).await?)?;
    Ok(Value::Array(
        rows.into_iter()
            .map(|(key, number)| json!({"id":key,"number":number}))
            .collect(),
    ))
}
#[derive(Default)]
struct Total {
    submitted: i128,
    approved: i128,
    paid: i128,
    outstanding: i128,
}
fn currency(s: &str) -> bool {
    matches!(s, "AUD" | "CHF" | "EUR" | "USD")
}
pub(super) async fn report(db: &mut PgConnection, p: Filters) -> Result<Value> {
    let (_, split_names) = authorize(db, p.p_staff).await?;
    if !p.p_staff && (p.p_lecturer.is_some() || p.p_customer.is_some() || p.p_course.is_some()) {
        return Err(DENIED);
    }
    let start = day(&p.p_from).ok_or(BAD)?;
    let end = day(&p.p_through).ok_or(BAD)?;
    if start > end
        || i64::from((end - start).get_days()) >= 366
        || p.p_currency.as_deref().is_some_and(|s| !currency(s))
        || p.p_state.as_deref().is_some_and(|s| {
            !matches!(
                s,
                "submitted" | "approved" | "rejected" | "correction" | "reimbursed"
            )
        })
    {
        return Err(BAD);
    }
    let rows = dao::report(db, split_names, &p).await?;
    if rows.len() > 5000 {
        return Err(ReadError::TooLarge);
    }
    let mut totals = BTreeMap::<String, Total>::new();
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let s = |i: usize| row.try_get::<&str, _>(i);
        let opt = |i: usize| row.try_get::<Option<&str>, _>(i);
        let value = totals.entry(s(14)?.to_string()).or_default();
        value.submitted += i128::from(cents(s(15)?)?);
        let n = i128::from(opt(16)?.map(cents).transpose()?.unwrap_or_default());
        value.approved += n;
        match s(9)? {
            "approved" => value.outstanding += n,
            "reimbursed" => value.paid += n,
            _ => {}
        }
        items.push(json!({"id":s(0)?,"claim_id":s(1)?,"lecturer_id":s(2)?,"lecturer_name":opt(3)?,"customer_id":opt(4)?,"customer_name":opt(5)?.or(opt(26)?),
   "course_id":opt(6)?,"session_id":opt(7)?,"session_starts_at":opt(8)?.map(instant).transpose()?,"state":s(9)?,"revision":row.try_get::<i32,_>(10)?,
   "category":s(11)?,"spent_on":s(12)?,"description":s(13)?,"currency":s(14)?,"requested_amount":s(15)?,"approved_amount":opt(16)?,
   "receipt_version_id":s(17)?,"receipt_name":s(18)?,"review_note":s(19)?,"invoice_id":opt(20)?,"invoice_number":opt(21)?,
   "invoice_state":opt(22)?,"paid_on":opt(23)?,"payment_reference":opt(24)?,"title":s(25)?}));
    }
    let totals=totals.into_iter().map(|(currency,t)|json!({"currency":currency,"submitted":decimal(t.submitted),"approved":decimal(t.approved),"paid":decimal(t.paid),"outstanding":decimal(t.outstanding)})).collect::<Vec<_>>();
    Ok(json!({"items":items,"totals":totals}))
}
