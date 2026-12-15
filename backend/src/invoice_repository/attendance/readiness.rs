use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Confirm {
    p_course_run_id: String,
    p_expected_version: i32,
    p_request_id: String,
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
    let (schedule, staff) =
        crate::invoice_repository::readiness::confirmation_receipt(db, &run).await?;
    sqlx::query(crate::activity_facts_sql::CONFIRM_INSERT)
        .bind(&run)
        .execute(&mut *db)
        .await?;
    let version: i32 =
        sqlx::query_scalar("select version from private.att_ready_settings for update")
            .fetch_one(&mut *db)
            .await?;
    if version != input.p_expected_version {
        return Err(STALE);
    }
    let updated = sqlx::query(crate::activity_facts_sql::CONFIRM_UPDATE)
        .bind(version.checked_add(1).ok_or(STALE)?)
        .bind(&schedule)
        .bind(staff)
        .bind(version)
        .bind(crate::invoice_repository::period::write_time())
        .execute(&mut *db)
        .await?;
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
    sqlx::query(crate::admin_activity::ATT_LOCK_EVENTS_COURSE_PREPARATION_SESSIONS_CONFIRMED)
        .bind(&run)
        .execute(db)
        .await?;
    Ok(Value::String(run))
}
