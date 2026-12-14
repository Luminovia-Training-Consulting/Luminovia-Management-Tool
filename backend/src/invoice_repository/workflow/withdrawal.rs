use super::{DENIED, Result, STALE, context, id};
use serde::Deserialize;
use serde_json::Value;
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Withdraw {
    p_comment_id: Option<String>,
    p_version: Option<i32>,
}

pub(super) async fn withdraw(db: &mut PgConnection, input: Withdraw) -> Result<Value> {
    let key = id(input.p_comment_id.as_deref().ok_or(DENIED)?)?;
    context(db, "luminovia.comment_id", &key).await?;
    let row=sqlx::query("select body,version,deleted_at is not null withdrawn from private.workflow_comment_row for update")
        .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let version: i32 = row.try_get("version")?;
    if input.p_version != Some(version) {
        return Err(STALE);
    }
    if row.try_get::<bool, _>("withdrawn")? {
        return Ok(Value::Null);
    }
    let next = version.checked_add(1).ok_or(STALE)?;
    let at = jiff::Timestamp::now().to_string();
    sqlx::query("insert into private.workflow_comment_revision(comment_id,version,actor_id,previous_body,action)
        values($1::text::uuid,$2,auth.uid(),$3,'withdraw')")
        .bind(&key).bind(version).bind(row.try_get::<&str,_>("body")?).execute(&mut *db).await?;
    sqlx::query("update private.workflow_comment_row set body='',deleted_at=$2::text::timestamptz,version=$1,updated_at=$2::text::timestamptz")
        .bind(next).bind(at).execute(&mut *db).await?;
    sqlx::query(crate::admin_activity::WORKFLOW_COMMENT_AUDIT)
        .bind(&key)
        .execute(db)
        .await?;
    Ok(Value::Null)
}
