//! Only the actor-scoped timesheet views supply these records. Never expose
//! staff-only access flags or infer the right to review from a client field.
use super::*;
use crate::invoice_repository::records::instant;
use serde::Serialize;
use sqlx::postgres::PgRow;

#[derive(Serialize)]
pub(super) struct Timesheet {
    id: String,
    session_id: String,
    lecturer_id: String,
    starts_at: String,
    ends_at: String,
    break_minutes: i32,
    note: String,
    state: String,
    version: i32,
    reviewed_by: Option<String>,
    reviewed_at: Option<String>,
    review_note: String,
    created_at: String,
    updated_at: String,
    claim_id: String,
    job_id: String,
    title: String,
    lecturer_name: String,
    time_zone: String,
    minutes: i64,
}

impl Timesheet {
    pub(super) fn read(row: PgRow) -> Result<Self> {
        let starts: &str = row.try_get("starts_at")?;
        let ends: &str = row.try_get("ends_at")?;
        let break_minutes: i32 = row.try_get("break_minutes")?;
        let elapsed = stamp(ends)?
            .as_microsecond()
            .checked_sub(stamp(starts)?.as_microsecond())
            .ok_or(INVALID)?;
        Ok(Self {
            id: row.try_get("id")?,
            session_id: row.try_get("session_id")?,
            lecturer_id: row.try_get("lecturer_id")?,
            starts_at: instant(starts)?,
            ends_at: instant(ends)?,
            break_minutes,
            note: row.try_get("note")?,
            state: row.try_get("state")?,
            version: row.try_get("version")?,
            reviewed_by: row.try_get("reviewed_by")?,
            reviewed_at: row
                .try_get::<Option<&str>, _>("reviewed_at")?
                .map(instant)
                .transpose()?,
            review_note: row.try_get("review_note")?,
            created_at: instant(row.try_get("created_at")?)?,
            updated_at: instant(row.try_get("updated_at")?)?,
            claim_id: row.try_get("claim_id")?,
            job_id: row.try_get("job_id")?,
            title: row.try_get("title")?,
            lecturer_name: row.try_get("lecturer_name")?,
            time_zone: row.try_get("time_zone")?,
            minutes: elapsed.div_euclid(60_000_000) - i64::from(break_minutes),
        })
    }
}
#[derive(Serialize)]
struct Session {
    id: String,
    claim_id: String,
    job_id: String,
    title: String,
    starts_at: String,
    ends_at: String,
    time_zone: String,
    editable: bool,
}

impl Session {
    fn read(row: PgRow) -> Result<Self> {
        Ok(Self {
            id: row.try_get("id")?,
            claim_id: row.try_get("claim_id")?,
            job_id: row.try_get("job_id")?,
            title: row.try_get("title")?,
            starts_at: instant(row.try_get("starts_at")?)?,
            ends_at: instant(row.try_get("ends_at")?)?,
            time_zone: row.try_get("time_zone")?,
            editable: !row.try_get::<bool, _>("invoiced")?,
        })
    }
}

pub(super) async fn read(db: &mut PgConnection, p: Period) -> Result<Value> {
    let (zone, review): (String, bool) =
        sqlx::query_as("select time_zone,review from private.staff_time_actor")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if p.p_all && !review {
        return Err(DENIED);
    }
    let from = day(&p.p_from)?;
    let until = day(&p.p_until)?;
    if until <= from || until.duration_since(from).as_secs() > 93 * 86400 {
        return Err(BAD);
    }
    let tz = TimeZone::get(&zone).map_err(|_| INVALID)?;
    let start = utc(midnight(from, &tz)?);
    let until_at = midnight(until, &tz)?;
    let end = utc(until_at);
    let session_cutoff = utc(until_at.min(jiff::Timestamp::now()));
    let rows = sqlx::query(
        "select id::text,session_id::text,lecturer_id::text,starts_at::text,ends_at::text,break_minutes,
         note,state,version,reviewed_by::text,reviewed_at::text,review_note,created_at::text,updated_at::text,
         claim_id::text,job_id::text,title,lecturer_name,time_zone
         from private.staff_time_items t where (own or $1) and t.starts_at<$2::text::timestamptz and t.ends_at>$3::text::timestamptz
         order by t.starts_at desc,t.id limit 501"
    ).bind(p.p_all).bind(&end).bind(&start).fetch_all(&mut *db).await?;
    if rows.len() > 500 {
        return Err(ReadError::TooLarge);
    }
    let items = rows
        .into_iter()
        .map(Timesheet::read)
        .collect::<Result<Vec<_>>>()?;
    let slots = sqlx::query(
        "select id::text,claim_id::text,job_id::text,title,starts_at::text,ends_at::text,time_zone,invoiced
         from private.staff_time_sessions s
         where s.starts_at<$1::text::timestamptz and s.ends_at>$2::text::timestamptz
         order by s.starts_at,s.id limit 501"
    ).bind(session_cutoff).bind(start).fetch_all(db).await?;
    if slots.len() > 500 {
        return Err(ReadError::TooLarge);
    }
    let sessions = slots
        .into_iter()
        .map(Session::read)
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"time_zone":zone,"can_review":review,"items":items,"sessions":sessions}))
}
