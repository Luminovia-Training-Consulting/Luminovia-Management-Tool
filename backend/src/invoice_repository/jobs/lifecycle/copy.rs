use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct CopyRun {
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
    let original = sqlx::query(
        "select own_lecturers_only,template_id::text,time_zone from private.duplicate_source where id=$1::text::uuid for share",
    )
    .bind(source)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    crate::invoice_repository::period::arm_stored_zone(db, original.try_get("time_zone")?).await?;
    let restricted = internal || original.try_get::<bool, _>(0)?;
    let origin = crate::invoice_repository::job_effects::origin(db, None).await?;
    crate::invoice_repository::authoring::template(db, original.try_get::<&str, _>(1)?, None)
        .await?;
    let target: String = sqlx::query_scalar(
        crate::invoice_repository::taxonomy::arm(
            db,
            crate::invoice_repository::business_activity::REVIEWED_CREATED_DUPLICATE_TARGET,
        )
        .await?,
    )
    .bind(source)
    .bind(restricted)
    .bind(origin)
    .fetch_one(&mut *db)
    .await?;
    crate::invoice_repository::taxonomy::owners(db, &[&target]).await?;
    crate::invoice_repository::authoring::clear(db).await?;
    crate::invoice_repository::job_effects::inserted(db).await?;

    sqlx::query(crate::invoice_repository::business_activity::REVIEWED_CREATED_DUPLICATE_TIMES)
        .bind(source)
        .bind(&target)
        .execute(&mut *db)
        .await?;
    sqlx::query(crate::admin_activity::DUPLICATE_EVENTS)
        .bind(&target)
        .bind(json!({"source":source}).to_string())
        .execute(db)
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
    let target: String = sqlx::query_scalar(
        crate::invoice_repository::business_activity::CREATED_LIFECYCLE_NEW_OFFER,
    )
    .bind(key)
    .bind(&run)
    .bind(title)
    .fetch_one(&mut *db)
    .await?;
    let slots = bounded(
        sqlx::query_scalar::<_, String>(
            "select id::text from private.lifecycle_slots where job_id=$1::text::uuid limit 50001",
        )
        .bind(key)
        .fetch_all(&mut *db)
        .await?,
    )?;
    let copied =
        sqlx::query(crate::invoice_repository::business_activity::CREATED_LIFECYCLE_SLOTS_2)
            .bind(key)
            .bind(&target)
            .bind(run)
            .execute(&mut *db)
            .await?;
    if slots.is_empty() || copied.rows_affected() != slots.len() as u64 {
        return Err(STALE);
    }
    let selected: Vec<String> = sqlx::query_scalar("select topic_id::text from private.lifecycle_subjects where job_id=$1::text::uuid limit 50001").bind(key).fetch_all(&mut *db).await?;
    sqlx::query(
        crate::invoice_repository::taxonomy::topics(
            db,
            &selected,
            crate::invoice_repository::taxonomy::sql::COPY_JOB,
        )
        .await?,
    )
    .bind(key)
    .bind(&target)
    .execute(&mut *db)
    .await?;
    // Keep the entire pricing policy. In particular a zero placeholder on
    // role-based offers must never become a fixed zero fee on the copy.
    let charged: bool = sqlx::query_scalar(
        "select commissioned from private.dispatch_prices where id=$1::text::uuid",
    )
    .bind(key)
    .fetch_one(&mut *db)
    .await?;
    if charged {
        crate::invoice_repository::pricing::resolved_split(db).await?;
        let saved=sqlx::query("insert into private.lifecycle_prices(job_id,organisation_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,
 lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode,regular_percent,senior_percent,policy_version,platform_percent_override,training_components,
 training_creation_preset,platform_share_per_teaching_day,platform_share_fixed_total)
 select $2::text::uuid,organisation_id,gross_amount,gross_total_amount,platform_percent,platform_total_amount,
 lecturer_net_amount,lecturer_net_total_amount,currency,pricing_mode,regular_percent,senior_percent,policy_version,platform_percent_override,training_components,
 training_creation_preset,platform_share_per_teaching_day,platform_share_fixed_total from private.lifecycle_prices where job_id=$1::text::uuid")
 .bind(key).bind(&target).execute(db).await?;
        if saved.rows_affected() != 1 {
            return Err(DENIED);
        }
    }
    Ok(target)
}
