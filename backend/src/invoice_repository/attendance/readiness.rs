use super::*;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Confirm {
    p_course_run_id: String,
    p_expected_version: i32,
    p_request_id: String,
}

async fn digests(db: &mut PgConnection, run: &str) -> Result<(String, String)> {
    // Preserve the exact UTC/PostgreSQL text representation used by released
    // schedule receipts. An unstaffed session contributes an empty suffix.
    let rows = sqlx::query(
        "select s.id::text,s.starts_at::text,s.ends_at::text,a.lecturer_id::text
 from private.training_slots s left join lateral (
 select distinct b.lecturer_id from private.training_staff_slots t
 join private.training_allocations b on b.job_id=t.job_id and b.run_id=t.run_id
 and b.starts_at=t.starts_at and b.ends_at=t.ends_at
 where t.run_id=s.run_id and (t.course_session_id is null or t.course_session_id=s.id)
 and t.starts_at=s.starts_at and t.ends_at=s.ends_at
 ) a on true where s.run_id=$1::text::uuid order by s.id,a.lecturer_id",
    )
    .bind(run)
    .fetch_all(db)
    .await?;
    let mut slots = BTreeMap::<String, (String, Vec<String>)>::new();
    for r in rows {
        let key = text(&r, "id")?;
        let time = format!("{key}:{}:{}", text(&r, "starts_at")?, text(&r, "ends_at")?);
        let (_, staff) = slots.entry(key.into()).or_insert_with(|| (time, vec![]));
        if let Some(person) = r.try_get::<Option<String>, _>("lecturer_id")? {
            staff.push(person)
        }
    }
    if slots.is_empty() {
        return Err(BAD);
    }
    let mut times = vec![];
    let mut people = vec![];
    for (key, (time, staff)) in slots {
        times.push(time);
        people.push(if staff.is_empty() {
            format!("{key}:")
        } else {
            format!("{key}:{{{}}}", staff.join(","))
        });
    }
    Ok((
        fingerprint(&times.join("|")),
        fingerprint(&people.join("|")),
    ))
}

pub(super) async fn confirm(db: &mut PgConnection, input: Confirm) -> Result<Value> {
    let run = id(&input.p_course_run_id)?;
    let req = id(&input.p_request_id)?;
    context(db, &run, "").await?;
    profile(db).await?;
    sqlx::query("select id from private.att_ready_run for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    advisory(db, &format!("course-readiness:{run}")).await?;
    let payload =
        json!({"action":"sessions_confirmed","run":run,"version":input.p_expected_version});
    let old:Option<(String,String)>=sqlx::query_as("select payload::text,result::text from private.att_ready_requests where request_id=$1::text::uuid")
 .bind(&req).fetch_optional(&mut *db).await?;
    if let Some((before, result)) = old {
        if parse(&before)? != payload {
            return Err(BAD);
        }
        return Ok(Value::String(result));
    }
    let (schedule, staff) = digests(db, &run).await?;
    sqlx::query("insert into private.att_ready_settings(course_run_id) values($1::text::uuid) on conflict do nothing")
 .bind(&run).execute(&mut *db).await?;
    let version: i32 =
        sqlx::query_scalar("select version from private.att_ready_settings for update")
            .fetch_one(&mut *db)
            .await?;
    if version != input.p_expected_version {
        return Err(STALE);
    }
    let updated=sqlx::query("update private.att_ready_settings set version=$1,confirmed_schedule=$2,confirmed_staffing=$3,
 confirmed_by=auth.uid(),confirmed_at=clock_timestamp(),updated_at=clock_timestamp() where version=$4")
 .bind(version.checked_add(1).ok_or(STALE)?).bind(&schedule).bind(staff).bind(version).execute(&mut *db).await?;
    if updated.rows_affected() != 1 {
        return Err(STALE);
    }
    sqlx::query(
        "insert into private.att_ready_requests(actor_id,request_id,payload,result)
 values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::uuid)",
    )
    .bind(req)
    .bind(payload.to_string())
    .bind(&run)
    .execute(&mut *db)
    .await?;
    sqlx::query(
        "insert into private.att_ready_events(course_run_id,actor_id,action,details)
 values($1::text::uuid,auth.uid(),'sessions_confirmed',$2::text::jsonb)",
    )
    .bind(&run)
    .bind(json!({"schedule":schedule}).to_string())
    .execute(&mut *db)
    .await?;
    sqlx::query(
        "insert into private.att_lock_events(actor_id,action,resource_id)
 values(auth.uid(),'course.preparation.sessions_confirmed',$1::text::uuid)",
    )
    .bind(&run)
    .execute(db)
    .await?;
    Ok(Value::String(run))
}
