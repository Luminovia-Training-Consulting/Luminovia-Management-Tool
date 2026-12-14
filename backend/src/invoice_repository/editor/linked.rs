//! Coordinate linked course edits with the same revision and request ledger
//! as direct job changes. Only venue and visibility are course-local fields.
use super::super::{
    catalogue::{
        context,
        courses::{lock_run, set_visibility},
    },
    jobs,
};
use super::run::Run;
use super::*;
pub(super) async fn save_if_linked(
    db: &mut PgConnection,
    key: &str,
    p: &Run,
    slots: &[(i64, i64)],
    set_language: bool,
) -> Result<bool> {
    let req = p.job_request_id.as_deref().map(id).transpose()?;
    if let Some(req) = &req {
        sqlx::query("select pg_advisory_xact_lock(hashtextextended('job-request:'||auth.uid()::text||$1,0))").bind(req).execute(&mut *db).await?;
    }
    context(db, key).await?;
    lock_run(db).await?;
    let jobs = sqlx::query_scalar::<_, String>(
        "select id::text from private.catalogue_course_offers order by id limit 2",
    )
    .fetch_all(&mut *db)
    .await?;
    let row=sqlx::query("select template_id::text,organisation_id::text,time_zone,delivery_type,teaching_language from private.catalogue_runs").fetch_one(&mut *db).await?;
    let current = row.try_get::<Option<&str>, _>("organisation_id")?;
    let next = optional(&p.organisation_id)?;
    if jobs.is_empty() {
        if current != next.as_deref() {
            if sqlx::query("select id from private.catalogue_times where starts_at<=$1::text::timestamptz limit 1")
 .bind(utc(Timestamp::now())).fetch_optional(&mut *db).await?.is_some(){return Err(EditError::Locked)}
            if sqlx::query(crate::invoice_repository::taxonomy::arm(db, crate::invoice_repository::business_activity::REVIEWED_UPDATED_CATALOGUE_COURSE_MOVE).await?).bind(key).bind(next).execute(&mut *db).await?.rows_affected()!=1{return Err(EditError::Locked)}
            crate::invoice_repository::taxonomy::owners(db, &[key]).await?;
        }
        return Ok(false);
    }
    if p.exam_required.is_some()
        || set_language
            && row.try_get::<Option<&str>, _>("teaching_language")?
                != p.teaching_language.as_deref().filter(|s| !s.is_empty())
    {
        return Err(EditError::Locked);
    }
    let mut patch = json!({});
    let template = id(&p.template_id)?;
    if template != row.try_get::<&str, _>("template_id")? {
        patch["course_template_id"] = json!(template);
    }
    if current != next.as_deref() {
        patch["organisation_id"] = json!(next.ok_or(EditError::Locked)?);
    }
    for (k, v) in [
        ("time_zone", &p.time_zone),
        ("delivery_type", &p.delivery_type),
    ] {
        if row.try_get::<&str, _>(k)? != v {
            patch[k] = json!(v);
        }
    }
    let mut old = Vec::new();
    for (a,b) in sqlx::query_as::<_,(String,String)>("select starts_at::text,ends_at::text from private.catalogue_times s order by s.starts_at,s.ends_at limit 61").fetch_all(&mut *db).await?{
 old.push((stamp(&a)?.as_microsecond(),stamp(&b)?.as_microsecond()));
 }
    if old != slots {
        patch["sessions"] = p.sessions.clone();
    }
    if patch != json!({}) {
        let [job] = jobs.as_slice() else {
            return Err(EditError::Locked);
        };
        jobs::edit_linked(
            db,
            job,
            p.expected_job_version.ok_or(EditError::Locked)?,
            req.as_deref().ok_or(EditError::Locked)?,
            patch,
        )
        .await?;
    }
    set_visibility(db, key, p.published, p.archived).await?;
    if sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_CATALOGUE_COURSE_RUNS_2,
    )
    .bind(key)
    .bind(&p.venue)
    .execute(&mut *db)
    .await?
    .rows_affected()
        != 1
    {
        return Err(STALE);
    }
    audit(db, "course.run.saved", key, json!({"linked":true})).await?;
    Ok(true)
}
