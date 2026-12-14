use super::*;
use crate::invoice_repository::learning_remaining::{
    attendance_register_status, completion_pdf_brand,
};
pub(super) async fn mark(db: &mut PgConnection, c: &Change<'_>) -> Result<Option<String>> {
    let report = c.kind == "attendance_report";
    require(c.has(if report { "learner" } else { "staff" }))?;
    let session = key(&c.data["session_id"])?;
    let user = if report {
        c.actor.clone()
    } else {
        key(&c.data["user_id"])?
    };
    sqlx::query(
        "select set_config('luminovia.ws_user',$1,true),set_config('luminovia.ws_session',$2,true)",
    )
    .bind(&user)
    .bind(&session)
    .execute(&mut *db)
    .await?;
    let row = decode(
        sqlx::query_scalar(
            "select to_jsonb(s)::text from private.ws_sessions s where s.id=$1::text::uuid",
        )
        .bind(&session)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(if report { BAD } else { DENIED })?,
    )?;
    let now =
        time(&one(db, "select to_jsonb(d)::text from private.ws_details d").await?["snapshot"])?;
    let start = time(&row["starts_at"])?;
    let end = time(&row["ends_at"])?;
    if report {
        if now.as_microsecond() < start.as_microsecond() - 900_000_000
            || now.as_microsecond() > end.as_microsecond() + 900_000_000
        {
            return Err(BAD);
        }
        sqlx::query("insert into private.ws_edit_attendance(session_id,user_id,state) select $1::text::uuid,auth.uid(),'reported' where not exists(select from private.ws_edit_attendance where session_id=$1::text::uuid and user_id=auth.uid())").bind(&session).execute(db).await?;
        return Ok(None);
    }
    require(end <= now)?;
    lock(db, "select user_id from private.ws_lock_enrolled for share").await?;
    let state = string(&c.data["state"])?;
    let reason = line(&c.data["reason"], 3, 500)?;
    let minutes = integer(&c.data["minutes"])?;
    let duration = (end.as_microsecond() - start.as_microsecond() + 59_999_999) / 60_000_000;
    if !matches!(state, "absent" | "attended")
        || minutes < 0
        || i64::from(minutes) > duration
        || (state == "absent" && minutes != 0)
    {
        return Err(BAD);
    }
    serial(db, format!("attendance:{session}:{user}")).await?;
    let old = sqlx::query_scalar::<_, String>(
        "select to_jsonb(a)::text from private.ws_edit_attendance a where a.user_id=$1::text::uuid",
    )
    .bind(&user)
    .fetch_optional(&mut *db)
    .await?
    .map(decode)
    .transpose()?;
    if old
        .as_ref()
        .and_then(|v| v["version"].as_i64())
        .unwrap_or_default()
        != i64::from(c.expected)
    {
        return Err(STALE);
    }
    if sqlx::query(
        "select id from private.ws_edit_cert where user_id=$1::text::uuid and revoked_at is null",
    )
    .bind(&user)
    .fetch_optional(&mut *db)
    .await?
    .is_some()
    {
        return Err(BAD);
    }
    let before = match &old {
      Some(existing) => existing.to_string(),
      None => sqlx::query_scalar("select to_jsonb(blank)::text from
        (select m.* from (values (1)) seed(n) left join private.ws_edit_attendance m on false) blank")
        .fetch_one(&mut *db).await?,
    };
    sqlx::query(crate::activity_facts_sql::WORKSPACE_ATTENDANCE)
        .bind(&session)
        .bind(&user)
        .bind(before)
        .bind(json!({"state":state,"minutes":minutes}).to_string())
        .bind(reason)
        .execute(&mut *db)
        .await?;
    let notice = old
        .as_ref()
        .is_none_or(|row| row["state"] != state || row["minutes"] != minutes)
        .then_some(Notice::Attendance {
            session: &session,
            learner: &user,
        });
    if let Some(notice) = notice {
        notice.arm(db, c.run).await?;
    }
    let milestone = crate::invoice_repository::course_hooks::Milestone::Attendance
        .arm(db, true)
        .await?;
    if let Some(old) = old.as_ref() {
        let prior_register = old["register_status"].as_str();
        let register = attendance_register_status(
            string(&old["state"])?,
            prior_register,
            state,
            prior_register,
        );
        sqlx::query("update private.ws_edit_attendance set state=$1,minutes=$2,register_status=$3,version=$6,updated_at=now() where user_id=$4::text::uuid and session_id=$5::text::uuid and version=$7 returning version")
            .bind(state).bind(minutes).bind(register).bind(&user).bind(&session)
            .bind(next_version(c.expected)?).bind(c.expected).fetch_optional(&mut *db).await?.ok_or(STALE)?;
    } else {
        sqlx::query("insert into private.ws_edit_attendance(session_id,user_id,state,minutes) values($1::text::uuid,$2::text::uuid,$3,$4)").bind(&session).bind(&user).bind(state).bind(minutes).execute(&mut *db).await?;
    }
    milestone.finish(db, &session).await?;
    if let Some(notice) = notice {
        notice.emit(db, &session).await?;
    }
    Ok(Some(session))
}
pub(super) async fn certificate(db: &mut PgConnection, c: &Change<'_>) -> Result<Option<String>> {
    if c.kind == "completion_revoke" {
        require(c.has("staff"))?;
        let target = key(&c.data["id"])?;
        let reason = line(&c.data["reason"], 3, 500)?;
        let user = sqlx::query_scalar::<_, String>(
            "select user_id::text from private.ws_edit_cert where id=$1::text::uuid",
        )
        .bind(&target)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
        serial(db, format!("completion:{}:{user}", c.run)).await?;
        let notice = Notice::CompletionRevoked(&target);
        notice.arm(db, c.run).await?;
        let milestone = crate::invoice_repository::course_hooks::Milestone::Completion
            .arm(db, true)
            .await?;
        sqlx::query(crate::invoice_repository::business_activity::UPDATED_WS_EDIT_CERT)
            .bind(reason)
            .bind(&target)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(BAD)?;
        milestone.finish(db, &target).await?;
        notice.emit(db, &target).await?;
        audit(
            db,
            "course.completion_revoked",
            &target,
            json!({"course_run_id":c.run,"reason":reason}),
        )
        .await?;
        return Ok(Some(target));
    }
    require(c.has("learner"))?;
    let status = super::super::super::progress::completion_status(db, c.run).await?;
    if status["state"] != "ready" {
        return Err(BAD);
    }
    let name: String = sqlx::query_scalar("select display_name from private.ws_writer")
        .fetch_one(&mut *db)
        .await?;
    let attendance: Vec<i64> = sqlx::query_scalar(
        "select minutes::bigint from private.ws_sessions where minutes is not null",
    )
    .fetch_all(&mut *db)
    .await?;
    let minutes = attendance
        .into_iter()
        .reduce(|total, minutes| total + minutes);
    let mut facts = json!({"participant":name,"course":c.scope["title"],"time_zone":c.scope["time_zone"],"starts_at":c.scope["starts_at"],"ends_at":c.scope["ends_at"],"verified_minutes":minutes,"quiz_passed":!status["quiz_version"].is_null(),"quiz_version":status["quiz_version"]});
    let policy = &status["policy"];
    if !policy.is_null() {
        facts["completion_policy_version"] = policy["version"].clone();
        facts["attendance_percent"] = policy["attendance_percent"].clone();
        for name in ["assignment", "competency"] {
            let x = &policy[name]["exception"];
            facts[format!("{name}_exception_revision")] = if flag(x, "accepted") {
                x["revision"].clone()
            } else {
                Value::Null
            };
        }
    }
    if !c.has("internal") {
        Notice::CompletionIssued.arm(db, c.run).await?;
    }
    let milestone = crate::invoice_repository::course_hooks::Milestone::Completion
        .arm(db, true)
        .await?;
    let brand = if c.has("internal") {
        None
    } else {
        completion_pdf_brand(db).await?
    };
    let target: String =
        sqlx::query_scalar(crate::invoice_repository::business_activity::CREATED_WS_EDIT_CERT)
            .bind(c.run)
            .bind(facts.to_string())
            .bind(brand)
            .fetch_one(&mut *db)
            .await?;
    milestone.finish(db, &target).await?;
    if !c.has("internal") {
        Notice::CompletionIssued.emit(db, &target).await?;
    }
    Ok(Some(target))
}
