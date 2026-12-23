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
use crate::invoice_repository::course_edit_dao::{CourseWrite, EditFields};
pub(super) async fn save_if_linked(
    db: &mut PgConnection,
    key: &str,
    p: &Run,
    slots: &[(i64, i64)],
    set_language: bool,
    admin_override: bool,
) -> Result<bool> {
    let req = p.job_request_id.as_deref().map(id).transpose()?;
    if let Some(req) = &req {
        crate::invoice_repository::context_dao::Lock::actor("job-request:", req)
            .acquire(&mut *db)
            .await?;
    }
    context(db, key).await?;
    lock_run(db).await?;
    let jobs = crate::invoice_repository::projection_dao::catalogue_course_offers()
        .scalar_all::<String>(&mut *db)
        .await?;
    let row = crate::invoice_repository::projection_dao::catalogue_runs()
        .row_one(&mut *db)
        .await?;
    let current = row.try_get::<Option<&str>, _>("organisation_id")?;
    let next = optional(&p.organisation_id)?;
    if jobs.is_empty() {
        if current != next.as_deref() {
            if !admin_override && dao::started(db, utc(Timestamp::now())).await? {
                return Err(EditError::Locked);
            }
            if CourseWrite::Move
                .update(
                    db,
                    EditFields {
                        id: key,
                        organisation: next.as_deref(),
                        ..Default::default()
                    },
                )
                .await?
                .rows_affected()
                != 1
            {
                return Err(EditError::Locked);
            }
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
    for (a, b) in dao::times(db).await? {
        old.push((stamp(&a)?.as_microsecond(), stamp(&b)?.as_microsecond()));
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
    if CourseWrite::Venue
        .update(
            db,
            EditFields {
                id: key,
                venue: &p.venue,
                ..Default::default()
            },
        )
        .await?
        .rows_affected()
        != 1
    {
        return Err(STALE);
    }
    audit(db, "course.run.saved", key, json!({"linked":true})).await?;
    Ok(true)
}
