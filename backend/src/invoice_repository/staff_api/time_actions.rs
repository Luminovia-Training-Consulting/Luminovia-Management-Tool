//! Timesheet commands run in one READ COMMITTED transaction. The lecturer
//! mutex is shared with claim changes and billing. Re-read state after locks.
use super::{timesheets::Timesheet, *};
use crate::{
    admin_activity::STAFF_CLOCK_AUDIT, identifiers::parse_uuid_bytes,
    invoice_repository::records::instant,
};
use jiff::Timestamp;
use sqlx::postgres::PgRow;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct History {
    p_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_id: String,
    #[serde(default)]
    p_expected_version: i32,
    p_payload: Interval,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Interval {
    session_id: String,
    starts_at: String,
    ends_at: String,
    break_minutes: i32,
    note: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manage {
    p_id: String,
    p_action: String,
    p_request_id: String,
    p_expected_version: i32,
    #[serde(default)]
    p_reason: String,
}

pub(super) fn fresh<T>(_: &T) -> bool {
    true
}
fn id(value: &str) -> Result<String> {
    parse_uuid_bytes(value).map_err(|_| BAD)?;
    Ok(value.to_ascii_lowercase())
}
fn one(count: u64) -> Result<()> {
    if count != 1 {
        return Err(ReadError::Conflict);
    }
    Ok(())
}
fn input_time(s: &str) -> Result<Timestamp> {
    if !s.ends_with('Z')
        && !matches!(
            s.as_bytes().last_chunk::<6>(),
            Some([
                b'+' | b'-',
                b'0'..=b'9',
                b'0'..=b'9',
                b':',
                b'0'..=b'9',
                b'0'..=b'9'
            ])
        )
    {
        return Err(BAD);
    }
    let at = s.parse::<Timestamp>().map_err(|_| BAD)?;
    if at.subsec_nanosecond() % 1000 != 0 {
        return Err(BAD);
    }
    Ok(at)
}
async fn scope(db: &mut PgConnection, key: &str) -> Result<(String, bool, bool)> {
    sqlx::query("select set_config('luminovia.time_id',$1,true)")
        .bind(key)
        .execute(&mut *db)
        .await?;
    sqlx::query_as("select id::text,review,exists(select from private.reader_roles where role in ('lecturer','senior_lecturer')) from private.staff_time_actor")
        .fetch_optional(db).await?.ok_or(DENIED)
}
async fn item(db: &mut PgConnection) -> Result<Value> {
    let row=sqlx::query("select id::text,session_id::text,lecturer_id::text,starts_at::text,ends_at::text,break_minutes,
        note,state,version,reviewed_by::text,reviewed_at::text,review_note,created_at::text,updated_at::text,
        claim_id::text,job_id::text,title,lecturer_name,time_zone from private.staff_time_items")
        .fetch_optional(db).await?.ok_or(DENIED)?;
    serde_json::to_value(Timesheet::read(row)?).map_err(|_| INVALID)
}
pub(super) async fn history(db: &mut PgConnection, p: History) -> Result<Value> {
    let key = id(&p.p_id)?;
    scope(db, &key).await?;
    if sqlx::query("select id from private.staff_time_items")
        .fetch_optional(&mut *db)
        .await?
        .is_none()
    {
        return Err(DENIED);
    }
    let mut rows=sqlx::query("select id::text,timesheet_id::text,actor_id::text,action,before_state::text,after_state::text,created_at::text
        from private.staff_time_history order by created_at,id limit 50001").fetch(db);
    let mut items = Vec::new();
    let mut bytes = 0;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let before = row.try_get::<Option<&str>, _>(4)?;
        let after = row.try_get::<&str, _>(5)?;
        bytes += before.map_or(0, str::len) + after.len() + 256;
        if bytes > 8 * 1024 * 1024 || items.len() >= 50000 {
            return Err(ReadError::TooLarge);
        }
        items.push(json!({"id":row.try_get::<&str,_>(0)?,"timesheet_id":row.try_get::<&str,_>(1)?,
            "actor_id":row.try_get::<Option<&str>,_>(2)?,"action":row.try_get::<&str,_>(3)?,
            "before_state":before.map(serde_json::from_str::<Value>).transpose().map_err(|_|INVALID)?,
            "after_state":serde_json::from_str::<Value>(after).map_err(|_|INVALID)?,
            "created_at":instant(row.try_get(6)?)?}));
    }
    Ok(Value::Array(items))
}

async fn lock(
    db: &mut PgConnection,
    actor: &str,
    owner: &str,
    session: &str,
    request: Option<&str>,
) -> Result<()> {
    let people: Vec<(String, bool)> = sqlx::query_as(
        "select id::text,active from private.staff_clock_profiles order by id for share",
    )
    .fetch_all(&mut *db)
    .await?;
    if !people.iter().any(|(i, a)| i == actor && *a) || !people.iter().any(|(i, _)| i == owner) {
        return Err(DENIED);
    }
    sqlx::query("select set_config('luminovia.time_session',$1,true),set_config('luminovia.time_request',$2,true)")
        .bind(session).bind(request.unwrap_or("")).execute(&mut *db).await?;
    if let Some(key) = request {
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("timesheet-request:{actor}{key}"))
            .execute(&mut *db)
            .await?;
    }
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(owner)
        .execute(db)
        .await?;
    Ok(())
}
async fn locked(
    db: &mut PgConnection,
    owner: &str,
    interval: Option<(Timestamp, Timestamp)>,
) -> Result<Option<PgRow>> {
    let claim = sqlx::query(
        "select status::text,lecturer_id::text from private.staff_clock_claims for update",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let session=sqlx::query("select starts_at::text,ends_at::text,released_at is not null from private.staff_clock_sessions")
        .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if claim.try_get::<&str, _>(1)? != owner {
        return Err(DENIED);
    }
    if claim.try_get::<&str, _>(0)? != "confirmed" || session.try_get::<bool, _>(2)? {
        return Err(if interval.is_some() { DENIED } else { BAD });
    }
    if let Some((start, end)) = interval
        && (start < stamp(session.try_get(0)?)? || end > stamp(session.try_get(1)?)?)
    {
        return Err(BAD);
    }
    if sqlx::query("select claim_id from private.staff_clock_billed limit 1")
        .fetch_optional(&mut *db)
        .await?
        .is_some()
    {
        return Err(BAD);
    }
    Ok(sqlx::query("select id::text,session_id::text,lecturer_id::text,starts_at::text,ends_at::text,break_minutes,note,
        state,version,reviewed_by::text,reviewed_at::text,review_note,created_at::text,updated_at::text from private.staff_clock_rows for update")
        .fetch_optional(db).await?)
}
fn prior(r: &PgRow) -> Result<Value> {
    Ok(
        json!({"id":r.try_get::<&str,_>(0)?,"session_id":r.try_get::<&str,_>(1)?,"lecturer_id":r.try_get::<&str,_>(2)?,
        "starts_at":instant(r.try_get(3)?)?,"ends_at":instant(r.try_get(4)?)?,"break_minutes":r.try_get::<i32,_>(5)?,
        "note":r.try_get::<&str,_>(6)?,"state":r.try_get::<&str,_>(7)?,"version":r.try_get::<i32,_>(8)?,
        "reviewed_by":r.try_get::<Option<&str>,_>(9)?,"reviewed_at":r.try_get::<Option<&str>,_>(10)?.map(instant).transpose()?,
        "review_note":r.try_get::<&str,_>(11)?,"created_at":instant(r.try_get(12)?)?,"updated_at":instant(r.try_get(13)?)?}),
    )
}
async fn record(
    db: &mut PgConnection,
    key: &str,
    action: &str,
    previous: Option<&PgRow>,
) -> Result<Value> {
    let after = item(db).await?;
    let before = previous.map(prior).transpose()?.map(|v| v.to_string());
    one(sqlx::query("insert into private.staff_clock_events(timesheet_id,actor_id,action,before_state,after_state)
        values($1::text::uuid,auth.uid(),$2,$3::text::jsonb,$4::text::jsonb)")
        .bind(key).bind(action).bind(before).bind(after.to_string()).execute(&mut *db).await?.rows_affected())?;
    one(sqlx::query(STAFF_CLOCK_AUDIT)
        .bind(format!("timesheet.{action}"))
        .bind(key)
        .execute(db)
        .await?
        .rows_affected())?;
    Ok(after)
}

pub(super) async fn save(db: &mut PgConnection, p: Save) -> Result<Value> {
    let key = id(&p.p_id)?;
    let (actor, _, teacher) = scope(db, &key).await?;
    if !teacher {
        return Err(DENIED);
    }
    let v = p.p_payload;
    let session = id(&v.session_id)?;
    let start = input_time(&v.starts_at)?;
    let end = input_time(&v.ends_at)?;
    let elapsed = end
        .as_microsecond()
        .checked_sub(start.as_microsecond())
        .ok_or(BAD)?;
    if p.p_expected_version < 0
        || v.note.contains('\0')
        || v.note.chars().count() > 2000
        || v.break_minutes < 0
        || elapsed > 86_400_000_000
        || elapsed / 60_000_000 <= i64::from(v.break_minutes)
    {
        return Err(BAD);
    }
    let clock: String = sqlx::query_scalar("select clock_timestamp()::text")
        .fetch_one(&mut *db)
        .await?;
    if end > stamp(&clock)? {
        return Err(BAD);
    }
    lock(db, &actor, &actor, &session, None).await?;
    let previous = locked(db, &actor, Some((start, end))).await?;
    if let Some(row) = &previous {
        let version: i32 = row.try_get("version")?;
        let state: &str = row.try_get("state")?;
        if p.p_expected_version == 0
            && version == 1
            && state == "draft"
            && stamp(row.try_get("starts_at")?)? == start
            && stamp(row.try_get("ends_at")?)? == end
            && row.try_get::<i32, _>("break_minutes")? == v.break_minutes
            && row.try_get::<&str, _>("note")? == v.note
        {
            return item(db).await;
        }
        if p.p_expected_version != version {
            return Err(ReadError::Conflict);
        }
        if !matches!(state, "draft" | "rejected") {
            return Err(BAD);
        }
        one(
            sqlx::query(super::super::business_activity::UPDATED_TEACHING_TIME)
                .bind(utc(start))
                .bind(utc(end))
                .bind(v.break_minutes)
                .bind(v.note)
                .bind(version.checked_add(1).ok_or(BAD)?)
                .bind(&key)
                .bind(version)
                .execute(&mut *db)
                .await?
                .rows_affected(),
        )?;
    } else {
        if p.p_expected_version != 0 {
            return Err(DENIED);
        }
        one(
            sqlx::query(super::super::business_activity::CREATED_TEACHING_TIME)
                .bind(&key)
                .bind(session)
                .bind(utc(start))
                .bind(utc(end))
                .bind(v.break_minutes)
                .bind(v.note)
                .execute(&mut *db)
                .await?
                .rows_affected(),
        )?;
    }
    record(db, &key, "saved", previous.as_ref()).await
}

pub(super) async fn manage(db: &mut PgConnection, p: Manage) -> Result<Value> {
    let key = id(&p.p_id)?;
    let req = id(&p.p_request_id)?;
    let (actor, review, teacher) = scope(db, &key).await?;
    let (required, next) = match p.p_action.as_str() {
        "submit" => ("draft", "submitted"),
        "approve" => ("submitted", "approved"),
        "reject" => ("submitted", "rejected"),
        "request_correction" => ("approved", "rejected"),
        _ => return Err(BAD),
    };
    if p.p_reason.contains('\0')
        || p.p_reason.chars().count() > 1000
        || (next == "rejected" && p.p_reason.trim().chars().count() < 5)
    {
        return Err(BAD);
    }
    let (owner, session): (String, String) =
        sqlx::query_as("select lecturer_id::text,session_id::text from private.staff_time_items")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let submit = p.p_action == "submit";
    if (submit && (!teacher || owner != actor)) || (!submit && !review) {
        return Err(DENIED);
    }
    lock(db, &actor, &owner, &session, Some(&req)).await?;
    let payload =
        json!({"id":key,"action":p.p_action,"version":p.p_expected_version,"reason":p.p_reason});
    if let Some((saved, result)) = sqlx::query_as::<_, (String, String)>(
        "select payload::text,result::text from private.staff_clock_requests",
    )
    .fetch_optional(&mut *db)
    .await?
    {
        if serde_json::from_str::<Value>(&saved).map_err(|_| INVALID)? != payload {
            return Err(BAD);
        }
        return serde_json::from_str(&result).map_err(|_| INVALID);
    }
    let prior = locked(db, &owner, None).await?.ok_or(DENIED)?;
    let version: i32 = prior.try_get("version")?;
    if p.p_expected_version != version {
        return Err(ReadError::Conflict);
    }
    if prior.try_get::<&str, _>("state")? != required {
        return Err(BAD);
    }
    let now: String = sqlx::query_scalar("select clock_timestamp()::text")
        .fetch_one(&mut *db)
        .await?;
    one(
        sqlx::query(super::super::business_activity::REVIEWED_TEACHING_TIME)
            .bind(next)
            .bind(version.checked_add(1).ok_or(BAD)?)
            .bind((!submit).then_some(&actor))
            .bind((!submit).then_some(&now))
            .bind(&p.p_reason)
            .bind(&now)
            .bind(&key)
            .bind(version)
            .execute(&mut *db)
            .await?
            .rows_affected(),
    )?;
    let result = record(db, &key, &p.p_action, Some(&prior)).await?;
    one(sqlx::query(
        "insert into private.staff_clock_requests(actor_id,request_id,payload,result)
        values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::jsonb)",
    )
    .bind(req)
    .bind(payload.to_string())
    .bind(result.to_string())
    .execute(&mut *db)
    .await?
    .rows_affected())?;
    if !submit {
        one(sqlx::query("insert into private.staff_clock_notice(user_id,kind,resource_id)
          values($1::text::uuid,'timesheet_reviewed',$2::text::uuid)
          on conflict(user_id,kind,resource_id) do update set read_at=null,created_at=clock_timestamp()")
          .bind(owner).bind(key).execute(db).await?.rows_affected())?;
    }
    Ok(result)
}
