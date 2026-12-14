use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Report {
    p_post_id: String,
    p_reason: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Resolve {
    p_report_id: String,
    p_resolved: Option<bool>,
}

pub(super) async fn report(db: &mut PgConnection, input: Report) -> Result<Value> {
    let post = id(&input.p_post_id)?;
    let thread: String = sqlx::query_scalar(
        "select thread_id::text from private.forum_entries where id=$1::text::uuid
        and deleted_at is null",
    )
    .bind(&post)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    context(db, &thread, &post).await?;
    let reason = bounded(&input.p_reason, 5, 2000)?;
    author_lock(db).await?;
    let existing: Option<String> = sqlx::query_scalar(
        "select id::text from private.forum_own_cases where post_id=$1::text::uuid",
    )
    .bind(&post)
    .fetch_optional(&mut *db)
    .await?;
    if let Some(key) = existing {
        return Ok(Value::String(key));
    }
    let (now,nth):(String,Option<String>)=sqlx::query_as(
 "select clock_timestamp()::text,(select r.created_at::text from private.forum_own_cases r order by r.created_at desc offset 4 limit 1)")
 .fetch_one(&mut *db).await?;
    if crate::invoice_repository::period::reached(&now, nth.as_deref(), 3600)? {
        return Err(LIMIT);
    }
    let result: String = sqlx::query_scalar(
        "insert into private.forum_new_report(post_id,reporter_id,reason)
        values($1::text::uuid,auth.uid(),$2) returning id::text",
    )
    .bind(post)
    .bind(reason)
    .fetch_one(db)
    .await?;
    Ok(Value::String(result))
}

pub(super) async fn resolve(db: &mut PgConnection, input: Resolve) -> Result<Value> {
    moderator(db).await?;
    let status = if input.p_resolved.ok_or(DENIED)? {
        "resolved"
    } else {
        "open"
    };
    let key = id(&input.p_report_id)?;
    sqlx::query("select set_config('luminovia.forum_report',$1,true)")
        .bind(&key)
        .execute(&mut *db)
        .await?;
    let changes = sqlx::query(
        "update private.forum_moderate_report set status=$1,handled_by=auth.uid()
        where id=$2::text::uuid",
    )
    .bind(status)
    .bind(&key)
    .execute(&mut *db)
    .await?;
    if changes.rows_affected() != 1 {
        return Err(BAD);
    }
    sqlx::query(
        "insert into private.forum_log_events(actor_id,action,resource_id)
        values(auth.uid(),'forum.report_reviewed',$1::text::uuid)",
    )
    .bind(key)
    .execute(db)
    .await?;
    Ok(Value::Null)
}
