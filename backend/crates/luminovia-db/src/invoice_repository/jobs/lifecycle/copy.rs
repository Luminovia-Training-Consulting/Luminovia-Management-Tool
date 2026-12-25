use crate::invoice_repository::jobs::activity_dao as writes;
mod wire_read_dao;
use super::*;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "DuplicateCourseRunInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct CopyRun {
    p_id: String,
}

pub(in crate::invoice_repository::jobs) async fn copy_run(
    db: &mut PgConnection,
    p: CopyRun,
) -> Result<Value> {
    let source = id(&p.p_id)?;
    Ok(Value::String(duplicate(db, &source, false).await?))
}
async fn duplicate(db: &mut PgConnection, source: &str, internal: bool) -> Result<String> {
    let original = crate::invoice_repository::projection_dao::duplicate_source_for_id(source)
        .row_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::context_dao::Lock::actor(
        "duplicate-course-run:",
        format!(":{source}"),
    )
    .acquire(&mut *db)
    .await?;
    crate::invoice_repository::period::arm_stored_zone(db, original.try_get("time_zone")?).await?;
    let restricted = internal || original.try_get::<bool, _>(0)?;
    let origin = crate::invoice_repository::job_effects::origin(db, None).await?;
    crate::invoice_repository::authoring::template(db, original.try_get::<&str, _>(1)?, None)
        .await?;
    crate::invoice_repository::taxonomy::arm(
        db,
        crate::invoice_repository::JobCommand::Duplicate.signature(),
    )
    .await?;
    let target = crate::invoice_repository::jobs::author_dao::duplicate(source, restricted, origin)
        .save(db)
        .await?;
    crate::invoice_repository::taxonomy::owners(db, &[&target]).await?;
    crate::invoice_repository::authoring::clear(db).await?;
    crate::invoice_repository::job_effects::inserted(db).await?;

    writes::duplicate(source, &target).apply(db).await?;
    crate::invoice_repository::journal_dao::duplicate_events(
        db,
        &target,
        &(json!({"source":source}).to_string()),
    )
    .await?;
    Ok(target)
}

pub(super) async fn job(
    db: &mut PgConnection,
    key: &str,
    row: &PgRow,
    values: &Value,
) -> Result<String> {
    let s = dispatch::scope(db, key).await?;
    let source = row
        .try_get::<Option<&str>, _>("course_run_id")?
        .ok_or(BAD)?;
    if !dispatch::rights::load(db, key, &s).await?.duplicate {
        return Err(DENIED);
    }
    let run = duplicate(db, source, row.try_get("company_internal")?).await?;
    let title = values["title"]
        .as_str()
        .unwrap_or(row.try_get("title")?)
        .trim();
    crate::invoice_repository::period::arm_stored_zone(db, row.try_get("time_zone")?).await?;
    let target = crate::invoice_repository::jobs::author_dao::copy_job(key, &run, title)
        .save(db)
        .await?;
    let slots = bounded(
        crate::invoice_repository::projection_dao::lifecycle_slots_for_job_id(key)
            .scalar_all::<String>(&mut *db)
            .await?,
    )?;
    let copied = writes::copy_slots(key, &target, &run).apply(db).await?;
    if slots.is_empty() || copied != slots.len() as u64 {
        return Err(STALE);
    }
    let selected: Vec<String> =
        crate::invoice_repository::projection_dao::lifecycle_subjects_for_job_id(key)
            .scalar_all(&mut *db)
            .await?;
    crate::invoice_repository::jobs::author_dao::Topic::Copy(key)
        .save(db, &target, &selected)
        .await?;
    // Keep the entire pricing policy. In particular a zero placeholder on
    // role-based offers must never become a fixed zero fee on the copy.
    let charged: bool = crate::invoice_repository::projection_dao::dispatch_prices_for_id(key)
        .scalar_one(&mut *db)
        .await?;
    if charged {
        crate::invoice_repository::pricing::resolved_split(db).await?;
        let saved = wire_read_dao::copy_prices(db, key, &target).await?;
        if saved != 1 {
            return Err(DENIED);
        }
    }
    Ok(target)
}
