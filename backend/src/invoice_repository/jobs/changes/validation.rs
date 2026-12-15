use super::*;
use crate::invoice_repository::{
    contracts::coverage, exchange::schedule as slots, links::secure_url, records::cents,
};
pub(super) fn time(us: i64) -> Result<String> {
    Timestamp::from_microsecond(us).map(utc).map_err(|_| BAD)
}
pub(super) fn normalize(old: &Value, patch: &Value) -> Result<Value> {
    let mut out = old.clone();
    let fields = out.as_object_mut().ok_or(INVALID)?;
    for k in [
        "session_evidence",
        "offer_sessions",
        "job_version",
        "claim_status",
        "amendment_version",
        "readiness",
    ] {
        fields.remove(k);
    }
    for (k, v) in patch.as_object().ok_or(BAD)? {
        if !matches!(
            k.as_str(),
            "sessions"
                | "location"
                | "scope"
                | "amount"
                | "total_amount"
                | "rate_unit"
                | "terms"
                | "cancel"
        ) {
            return Err(BAD);
        }
        fields.insert(k.to_owned(), v.clone());
    }
    for (k, max) in [("location", 500), ("scope", 12000), ("terms", 12000)] {
        let s = out[k].as_str().ok_or(BAD)?;
        if s.contains('\0') || s.chars().count() > max {
            return Err(BAD);
        }
    }
    if !out["cancel"].is_boolean()
        || out["delivery_type"] == "online"
            && out["location"] != old["location"]
            && !secure_url(out["location"].as_str().ok_or(BAD)?)
    {
        return Err(BAD);
    }
    let desired = slots(&out["sessions"], true)?;
    let original = slots(&old["sessions"], true)?;
    let now = Timestamp::now().as_microsecond();
    if desired.is_empty()
        || desired.windows(2).any(|s| s[1].0 < s[0].1)
        || desired.iter().any(|t| t.0 <= now && !original.contains(t))
    {
        return Err(BAD);
    }
    let sessions = desired
        .into_iter()
        .map(|(a, b)| Ok(json!({"starts_at":time(a)?,"ends_at":time(b)?})))
        .collect::<Result<Vec<_>>>()?;
    out["sessions"] = Value::Array(sessions);
    let rate = amounts::amount(&out["amount"])?;
    let total = amounts::amount(&out["total_amount"])?;
    if !(0..=999_999_999_999).contains(&rate)
        || !(0..=999_999_999_999).contains(&total)
        || ((rate == 0 || total == 0) && amounts::changed(old, &out)?)
        || !matches!(
            out["rate_unit"].as_str(),
            Some("fixed_total" | "per_day" | "per_hour" | "per_teaching_unit")
        )
        || out["rate_unit"] == "fixed_total" && rate != total
    {
        return Err(BAD);
    }
    Ok(out)
}
pub(super) fn commission(s: &Source, proposal: &Value) -> Result<()> {
    if !amounts::changed(&s.snapshot, proposal)? {
        return Ok(());
    }
    if flag(&s.row, "company_internal")? {
        return Err(BAD);
    }
    if s.commissioned
        && (proposal["currency"] != text(&s.row, "gross_currency")?
            || proposal["rate_unit"] != s.snapshot["rate_unit"]
            || amounts::amount(&proposal["amount"])? > cents(text(&s.row, "gross_amount")?)?
            || amounts::amount(&proposal["total_amount"])?
                > cents(text(&s.row, "gross_total_amount")?)?)
    {
        return Err(BAD);
    }
    Ok(())
}
async fn shared(
    db: &mut PgConnection,
    s: &Source,
    p: &Value,
    course: &schedule::Course,
) -> Result<()> {
    if !course.shared() {
        return Err(STALE);
    }
    let old = &s.snapshot;
    let run = text(&s.row, "course_run_id")?;
    let previous = &old["sessions"];
    let next = &p["sessions"];
    if previous == next
        || normalize(
            old,
            &json!({"sessions":next,"terms":p["terms"],"amount":p["amount"],"total_amount":p["total_amount"]}),
        )? != *p
    {
        return Err(BAD);
    }
    let original = slots(previous, true)?;
    let desired = slots(next, true)?;
    let first = desired.first().ok_or(BAD)?.0;
    let now = Timestamp::now().as_microsecond();
    if !desired.iter().any(|t| t.0 > now)
        || original.iter().any(|t| t.0 <= now && !desired.contains(t))
    {
        return Err(STALE);
    }
    let commercial = amounts::changed(old, p)? || old["terms"] != p["terms"];
    if commercial && (!s.future()? || flag(&s.row, "evidence")?) {
        return Err(STALE);
    }
    let resized = original.len() != desired.len() || !s.future()?;
    let same = |zone: &str, unit: &str| -> Result<bool> {
        Ok(amounts::quantity(previous, zone, unit)? == amounts::quantity(next, zone, unit)?)
    };
    if (commercial || resized) && !same(text(&s.row, "time_zone")?, text(&s.row, "rate_unit")?)? {
        return Err(BAD);
    }
    for row in sqlx::query("select status,claim_deadline::text,time_zone,rate_unit from private.change_offer_terms where run_id=$1::text::uuid").bind(run).fetch_all(&mut *db).await?{
 if text(&row,"status")?=="published"&&let Some(deadline)=optional(&row,"claim_deadline")?&&stamp(deadline)?.as_microsecond()>first{return Err(STALE)}
 if resized&&!same(text(&row,"time_zone")?,text(&row,"rate_unit")?)?{return Err(BAD)}
 }
    for r in bounded(sqlx::query("select starts_at::text,ends_at::text from private.change_pinned where run_id=$1::text::uuid limit 50001").bind(run).fetch_all(&mut *db).await?)?{
 if !desired.contains(&span(&r)?){return Err(STALE)}
 }
    if first < original.first().ok_or(BAD)?.0
        && sqlx::query_scalar::<_, bool>(
            "select active from private.change_courses where id=$1::text::uuid",
        )
        .bind(run)
        .fetch_one(&mut *db)
        .await?
    {
        return Err(STALE);
    }
    let times=sqlx::query("select starts_at::text,ends_at::text,attendance,history,evidence from private.change_slots s where course_run_id=$1::text::uuid order by s.starts_at,s.id limit 61").bind(run).fetch_all(db).await?;
    for (i, t) in times.iter().enumerate() {
        if flag(t, "attendance")? || flag(t, "history")? || flag(t, "evidence")? {
            let target = span(t)?;
            if !desired.contains(&target)
                || times.len() == desired.len() && desired.get(i) != Some(&target)
            {
                return Err(STALE);
            }
        }
    }
    Ok(())
}
fn span(r: &PgRow) -> Result<(i64, i64)> {
    Ok((
        stamp(text(r, "starts_at")?)?.as_microsecond(),
        stamp(text(r, "ends_at")?)?.as_microsecond(),
    ))
}
pub(super) async fn validate(
    db: &mut PgConnection,
    s: &Source,
    p: &Value,
    course: Option<&schedule::Course>,
    coordination: bool,
) -> Result<()> {
    let group = course.is_some_and(schedule::Course::group);
    if let Some(c) = course.filter(|_| group) {
        shared(db, s, p, c).await?;
    }
    if coordination {
        // Company schedule drafts must not leak the instructor's private calendar.
        return if group { Ok(()) } else { Err(BAD) };
    }
    let old = &s.snapshot;
    let r = &s.row;
    let original = slots(&old["sessions"], true)?;
    if !s.clean
        || flag(r, "under_review")?
        || flag(r, "released")?
        || flag(r, "replacement")?
        || old["claim_status"] != "confirmed"
        || original.is_empty()
        || original != slots(&old["offer_sessions"], false)?
        || !group
            && (!s.future()?
                || flag(r, "submitted")?
                || r.try_get::<i32, _>("capacity")? != 1
                || flag(r, "sibling")?)
    {
        return Err(BAD);
    }
    if !flag(r, "teacher")? {
        return Err(DENIED);
    }
    if p["cancel"] == true {
        return Ok(());
    }
    let desired = slots(&p["sessions"], true)?;
    let linked = !old["course_run_id"].is_null()
        || old["offer_sessions"]
            .as_array()
            .ok_or(INVALID)?
            .iter()
            .any(|v| !v["course_session_id"].is_null());
    if linked
        && p.get("retire_session_id").is_none()
        && original != desired
        && !group
        && (old["course_run_id"].is_null()
            || !s.editable(course)?
            || original.len() != desired.len())
    {
        return Err(STALE);
    }
    let first = desired.first().ok_or(BAD)?.0;
    let last = desired.last().ok_or(BAD)?.1;
    if flag(r, "requires_contract")? {
        let contracts=bounded(sqlx::query("select id::text,parent_contract_id::text,version as contract_version,effective_from::text,expires_at::text,status,revoked_at is not null revoked from private.amend_agreements limit 50001").fetch_all(&mut *db).await?)?;
        if coverage(&contracts, first, last)?.is_none() {
            return Err(BAD);
        }
    }
    for r in bounded(sqlx::query("select starts_at::text,ends_at::text from (select starts_at,ends_at from private.amend_other union all select starts_at,ends_at from private.amend_calendar union all select starts_at,ends_at from private.amend_blocked) busy where starts_at<$1::text::timestamptz and ends_at>$2::text::timestamptz limit 50001")
 .bind(time(last)?).bind(time(first)?).fetch_all(db).await?)?{
 let (a,b)=span(&r)?;
 if desired.get(desired.partition_point(|(_,end)|*end<=a)).is_some_and(|(start,_)|*start<b){return Err(STALE)}
 }
    Ok(())
}
