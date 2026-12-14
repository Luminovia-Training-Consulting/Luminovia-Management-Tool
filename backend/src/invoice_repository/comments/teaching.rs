use super::{CONFLICT, DENIED, Result, context, uuid};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Outline {
    p_run_id: Option<String>,
    p_version_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Exam {
    p_run_id: Option<String>,
    p_version: Option<i32>,
}

/// Only the selected document's instructor (or the actor for an exam)
/// enters this check. No filenames, digests or object paths are read until
/// the scope has been established and the final document fences pass.
async fn authorize_day(db: &mut PgConnection) -> Result<()> {
    use crate::invoice_repository::period::{stamp, teaching_dates};
    use jiff::tz::TimeZone;
    // Only one matching instant pair is needed. Avoid loading a whole
    // multi-year roster when the first valid session establishes the scope.
    let mut after: Option<String> = None;
    loop {
        let candidates = sqlx::query(
            "select slot_id::text,lecturer_id::text,starts_at::text,ends_at::text,time_zone
             from private.comment_teaching_candidates x
             where $1::text is null or x.slot_id>$1::text::uuid
             order by x.slot_id limit 16",
        )
        .bind(after.as_deref())
        .fetch_all(&mut *db)
        .await?;
        for row in &candidates {
            let zone: &str = row.try_get("time_zone")?;
            let start: &str = row.try_get("starts_at")?;
            let end: &str = row.try_get("ends_at")?;
            let (first, last) = teaching_dates(
                &TimeZone::get(zone).map_err(|_| DENIED)?,
                stamp(start)?,
                stamp(end)?,
            )?;
            if first > last {
                continue;
            }
            sqlx::query(
                "select set_config('luminovia.comment_slot_id',$1,true),
           set_config('luminovia.comment_teacher',$2,true),
           set_config('luminovia.comment_start',$3,true),
           set_config('luminovia.comment_end',$4,true),
           set_config('luminovia.comment_zone',$5,true)",
            )
            .bind(row.try_get::<&str, _>("slot_id")?)
            .bind(row.try_get::<&str, _>("lecturer_id")?)
            .bind(start)
            .bind(end)
            .bind(zone)
            .execute(&mut *db)
            .await?;
            return Ok(());
        }
        if candidates.len() < 16 {
            return Err(DENIED);
        }
        after = Some(candidates.last().ok_or(DENIED)?.try_get("slot_id")?);
    }
}
pub(super) async fn outline(db: &mut PgConnection, input: Outline) -> Result<Value> {
    let course = uuid(input.p_run_id.as_deref().ok_or(DENIED)?)?;
    let version = uuid(input.p_version_id.as_deref().ok_or(DENIED)?)?;
    context(db, "luminovia.comment_teaching_run", &course).await?;
    context(db, "luminovia.comment_teaching_version", &version).await?;
    authorize_day(db).await?;
    let file=sqlx::query("select version_id::text,name,mime_type,size_bytes,sha256 from private.comment_teaching_outline")
        .fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(json!({
        "version_id":file.try_get::<&str,_>("version_id")?,
        "name":file.try_get::<&str,_>("name")?,
        "mime_type":file.try_get::<&str,_>("mime_type")?,
        "size_bytes":file.try_get::<i64,_>("size_bytes")?,
        "sha256":file.try_get::<&str,_>("sha256")?,
    }))
}

pub(super) async fn prepare_exam(db: &mut PgConnection, input: Exam) -> Result<Value> {
    let course = uuid(input.p_run_id.as_deref().ok_or(DENIED)?)?;
    context(db, "luminovia.comment_teaching_run", &course).await?;
    sqlx::query("select id from private.comment_teaching_write_actor for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query(
        "select pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended(auth.uid()::text,0))",
    )
    .execute(&mut *db)
    .await?;
    authorize_day(db).await?;
    sqlx::query("select id from private.comment_teaching_staff where lecturer_id=auth.uid()")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let version: i32 =
        sqlx::query_scalar("select version from private.comment_teaching_write_exam for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(CONFLICT)?;
    if input.p_version != Some(version) {
        return Err(CONFLICT);
    }
    let previous: Option<i32> = sqlx::query_scalar(
        "select exam_version from private.comment_teaching_write_preparation for update",
    )
    .fetch_optional(&mut *db)
    .await?;
    match previous {
        Some(current) if current == version => {}
        Some(_) => {
            let action_time = jiff::Timestamp::now().to_string();
            sqlx::query("update private.comment_teaching_write_preparation set exam_version=$1,prepared_at=$2::text::timestamptz")
                .bind(version).bind(action_time).execute(db).await?;
        }
        None => {
            sqlx::query("insert into private.comment_teaching_write_preparation(run_id,lecturer_id,exam_version)
                values($1::text::uuid,auth.uid(),$2)")
                .bind(&course).bind(version).execute(db).await?;
        }
    }
    Ok(json!(version))
}
