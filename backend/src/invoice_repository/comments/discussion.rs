use super::{BAD, CONFLICT, DENIED, Result, uuid};
use crate::invoice_repository::{
    ReadError,
    period::{Cursor, reached, stamp, utc},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Resource {
    p_kind: Option<String>,
    p_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_kind: Option<String>,
    p_id: Option<String>,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "page_size")]
    p_limit: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Add {
    p_kind: Option<String>,
    p_id: Option<String>,
    p_body: Option<String>,
    p_request_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    p_comment_id: Option<String>,
    p_body: Option<String>,
    p_version: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Moderate {
    p_comment_id: Option<String>,
    p_hidden: Option<bool>,
    p_reason: Option<String>,
    p_version: Option<i32>,
}

fn page_size() -> Option<i64> {
    Some(40)
}

async fn resource(
    db: &mut PgConnection,
    kind: Option<&str>,
    id: Option<&str>,
) -> Result<(String, String, bool, bool)> {
    let kind = kind
        .filter(|kind| matches!(*kind, "job" | "template"))
        .ok_or(DENIED)?;
    let id = uuid(id.ok_or(DENIED)?)?;
    super::context(db, "luminovia.comment_kind", kind).await?;
    super::context(db, "luminovia.comment_resource", &id).await?;
    let (active, moderator): (bool, bool) =
        sqlx::query_as("select not archived,moderator from private.comment_resource_scope")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
    Ok((kind.to_owned(), id, active, moderator))
}

pub(super) async fn context(db: &mut PgConnection, input: Resource) -> Result<Value> {
    let (_, _, can_post, can_moderate) =
        resource(db, input.p_kind.as_deref(), input.p_id.as_deref()).await?;
    Ok(json!({"can_post":can_post,"can_moderate":can_moderate}))
}

fn row(row: &PgRow) -> Result<Value> {
    Ok(json!({
        "id":row.try_get::<&str,_>("id")?,
        "author_id":row.try_get::<&str,_>("author_id")?,
        "author_name":row.try_get::<&str,_>("author_name")?,
        "body":row.try_get::<&str,_>("body")?,
        "version":row.try_get::<i32,_>("version")?,
        "hidden":row.try_get::<bool,_>("hidden")?,
        "withdrawn":row.try_get::<bool,_>("withdrawn")?,
        "moderation_reason":row.try_get::<&str,_>("moderation_reason")?,
        "created_at":utc(stamp(row.try_get("created_at")?)?),
        "updated_at":utc(stamp(row.try_get("updated_at")?)?),
        "mine":row.try_get::<bool,_>("mine")?,
    }))
}

pub(super) async fn list(db: &mut PgConnection, input: Page) -> Result<Value> {
    resource(db, input.p_kind.as_deref(), input.p_id.as_deref()).await?;
    let cursor = Cursor::new(
        input.p_before_at,
        input.p_before_id,
        input.p_limit.ok_or(BAD)?,
        100,
    )?;
    let rows = sqlx::query(
        "select c.id::text,c.author_id::text,c.author_name,c.body,c.version,c.hidden,c.withdrawn,
         c.moderation_reason,c.created_at::text,c.updated_at::text,c.mine
         from private.comment_visible c
         where ($1::text is null or (c.created_at,c.id)<($1::text::timestamptz,$2::text::uuid))
         order by c.created_at desc,c.id desc limit $3",
    )
    .bind(cursor.at)
    .bind(cursor.key)
    .bind(cursor.limit)
    .fetch_all(db)
    .await?;
    rows.iter()
        .map(row)
        .collect::<Result<Vec<_>>>()
        .map(Value::Array)
}

fn body(value: Option<&str>) -> Result<&str> {
    let value = value.ok_or(BAD)?;
    if !(1..=5000).contains(&value.trim_matches(' ').chars().count())
        || value
            .chars()
            .any(|c| matches!(c,'\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}'))
    {
        return Err(BAD);
    }
    Ok(value)
}

pub(super) async fn add(db: &mut PgConnection, input: Add) -> Result<Value> {
    let (kind, target, can_post, _) =
        resource(db, input.p_kind.as_deref(), input.p_id.as_deref()).await?;
    if !can_post {
        return Err(DENIED);
    }
    let request = uuid(input.p_request_id.as_deref().ok_or(BAD)?)?;
    let text = body(input.p_body.as_deref())?;
    super::context(db, "luminovia.comment_request", &request).await?;
    sqlx::query("select pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('resource-comment:'||auth.uid()::text,0))")
        .execute(&mut *db).await?;
    let old=sqlx::query(
        "select id::text,job_id::text,template_id::text,body,version from private.comment_actor_receipt",
    ).fetch_optional(&mut *db).await?;
    let job = (kind == "job").then_some(target.as_str());
    let template = (kind == "template").then_some(target.as_str());
    if let Some(old) = old {
        if old.try_get::<Option<&str>, _>("job_id")? != job
            || old.try_get::<Option<&str>, _>("template_id")? != template
            || old.try_get::<&str, _>("body")? != text
            || old.try_get::<i32, _>("version")? != 1
        {
            return Err(BAD);
        }
        return Ok(json!(old.try_get::<&str, _>("id")?));
    }
    let events=sqlx::query_as::<_,(String,Option<String>)>(
 "select statement_timestamp()::text,c.created_at::text from private.comment_author_times c order by c.created_at desc limit 100")
 .fetch_all(&mut *db).await?;
    let now = &events.first().ok_or(DENIED)?.0;
    let nth = |index: usize| events.get(index).and_then(|r| r.1.as_deref());
    if reached(now, nth(9), 60)? || reached(now, nth(99), 86400)? {
        return Err(ReadError::RateLimited);
    }
    let id: String = sqlx::query_scalar(
        "insert into private.comment_add_row(job_id,template_id,author_id,request_id,body)
         values($1::text::uuid,$2::text::uuid,auth.uid(),$3::text::uuid,$4) returning id::text",
    )
    .bind(job)
    .bind(template)
    .bind(request)
    .bind(text)
    .fetch_one(&mut *db)
    .await?;
    super::context(db, "luminovia.comment_id", &id).await?;
    sqlx::query(
        "insert into private.comment_add_audit(actor_id,action,resource_id)
        values(auth.uid(),'comment.created',$1::text::uuid)",
    )
    .bind(&id)
    .execute(db)
    .await?;
    Ok(json!(id))
}

async fn current(db: &mut PgConnection, key: &str, moderating: bool) -> Result<PgRow> {
    super::context(db, "luminovia.comment_id", key).await?;
    let sql = if moderating {
        "select version,body,hidden,moderation_reason,deleted_at is not null withdrawn from private.comment_moderate_row for update"
    } else {
        "select version,body,hidden,moderation_reason,deleted_at is not null withdrawn from private.comment_edit_row for update"
    };
    sqlx::query(sql).fetch_optional(db).await?.ok_or(DENIED)
}

fn revision(row: &PgRow, expected: Option<i32>) -> Result<(i32, i32)> {
    let previous: i32 = row.try_get("version")?;
    if expected != Some(previous) || row.try_get::<bool, _>("withdrawn")? {
        return Err(CONFLICT);
    }
    Ok((previous, previous.checked_add(1).ok_or(CONFLICT)?))
}

pub(super) async fn edit(db: &mut PgConnection, input: Edit) -> Result<Value> {
    let id = uuid(input.p_comment_id.as_deref().ok_or(DENIED)?)?;
    let old = current(db, &id, false).await?;
    let (previous, next) = revision(&old, input.p_version)?;
    let text = body(input.p_body.as_deref())?;
    let last = old.try_get::<&str, _>("body")?;
    if last == text {
        return Ok(Value::Null);
    }
    sqlx::query("insert into private.comment_edit_revision(comment_id,version,actor_id,previous_body,action)
        values($1::text::uuid,$2,auth.uid(),$3,'edit')")
        .bind(&id).bind(previous).bind(last).execute(&mut *db).await?;
    sqlx::query(
        "update private.comment_edit_row set body=$1,version=$2,updated_at=clock_timestamp()",
    )
    .bind(text)
    .bind(next)
    .execute(&mut *db)
    .await?;
    sqlx::query(
        "insert into private.comment_edit_audit(actor_id,action,resource_id)
        values(auth.uid(),'comment.edited',$1::text::uuid)",
    )
    .bind(&id)
    .execute(db)
    .await?;
    Ok(Value::Null)
}

pub(super) async fn moderate(db: &mut PgConnection, input: Moderate) -> Result<Value> {
    let id = uuid(input.p_comment_id.as_deref().ok_or(DENIED)?)?;
    let old = current(db, &id, true).await?;
    let (previous, next) = revision(&old, input.p_version)?;
    let hidden = input.p_hidden.ok_or(BAD)?;
    let reason = input.p_reason.as_deref().ok_or(BAD)?.trim_matches(' ');
    if !(1..=1000).contains(&reason.chars().count()) || reason.contains('\0') {
        return Err(BAD);
    }
    if hidden == old.try_get::<bool, _>("hidden")?
        && Some(reason) == old.try_get::<Option<&str>, _>("moderation_reason")?
    {
        return Ok(Value::Null);
    }
    let (decision, audit) = if hidden {
        ("hide", "comment.hidden")
    } else {
        ("restore", "comment.restored")
    };
    sqlx::query("insert into private.comment_moderate_revision(comment_id,version,actor_id,previous_body,action,reason)
        values($1::text::uuid,$2,auth.uid(),$3,$4,$5)")
        .bind(&id).bind(previous).bind(old.try_get::<&str,_>("body")?).bind(decision).bind(reason)
        .execute(&mut *db).await?;
    sqlx::query("update private.comment_moderate_row set hidden=$1,moderation_reason=$2,version=$3,updated_at=clock_timestamp()")
        .bind(hidden).bind(reason).bind(next).execute(&mut *db).await?;
    sqlx::query(
        "insert into private.comment_moderate_audit(actor_id,action,resource_id,details)
        values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)",
    )
    .bind(audit)
    .bind(&id)
    .bind(json!({"reason":reason}).to_string())
    .execute(db)
    .await?;
    Ok(Value::Null)
}
