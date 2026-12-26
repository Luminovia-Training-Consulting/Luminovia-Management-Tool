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
    let next_lang = p.teaching_language.as_deref().filter(|s| !s.is_empty());
    let lang_changed =
        set_language && row.try_get::<Option<&str>, _>("teaching_language")? != next_lang;
    if !admin_override && (p.exam_required.is_some() || lang_changed) {
        return Err(EditError::Locked);
    }
    let mut patch = json!({});
    let template = id(&p.template_id)?;
    if template != row.try_get::<&str, _>("template_id")? {
        patch["course_template_id"] = json!(template);
    }
    if current != next.as_deref() {
        patch["organisation_id"] = match next {
            Some(org) => json!(org),
            None if admin_override => Value::Null,
            None => return Err(EditError::Locked),
        };
    }
    if admin_override && lang_changed {
        patch["teaching_language"] = json!(next_lang);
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
        if jobs.len() == 1 {
            let job = &jobs[0];
            let version = match p.expected_job_version {
                Some(v) => v,
                None if admin_override => {
                    crate::invoice_repository::projection_dao::lifecycle_offer_for_id_details(job)
                        .scalar_one(&mut *db)
                        .await?
                }
                None => return Err(EditError::Locked),
            };
            let request_id = match req.clone() {
                Some(r) => r,
                None if admin_override => crate::invoice_repository::request_keys::fresh()?,
                None => return Err(EditError::Locked),
            };
            jobs::edit_linked(db, job, version, &request_id, patch, admin_override).await?;
        } else if admin_override {
            let mut rest_patch = patch.clone();
            if let Some(obj) = rest_patch.as_object_mut() {
                obj.remove("sessions");
                obj.remove("course_template_id");
                obj.remove("teaching_language");
            }
            let job_refs: Vec<&str> = jobs.iter().map(String::as_str).collect();
            let (sql, args) = crate::invoice_repository::builder::statement(
                sea_query::Query::select()
                    .expr_as(crate::invoice_repository::builder::text("id"), "id")
                    .column("lifecycle_version")
                    .from(("private", "lifecycle_offer"))
                    .and_where(crate::invoice_repository::builder::uuid_set(
                        "id", &job_refs,
                    )),
            );
            let mut versions: std::collections::HashMap<String, i32> =
                sqlx::query_as_with::<_, (String, i32), _>(sql, args)
                    .fetch_all(&mut *db)
                    .await?
                    .into_iter()
                    .collect();
            for (idx, job) in jobs.iter().enumerate() {
                let version: i32 = versions.remove(job).ok_or(ReadError::Invalid)?;
                let request_id: String = crate::invoice_repository::request_keys::fresh()?;
                let job_patch = if idx == 0 {
                    patch.clone()
                } else {
                    rest_patch.clone()
                };
                if job_patch != json!({}) {
                    jobs::edit_linked(db, job, version, &request_id, job_patch, true).await?;
                }
            }
        } else {
            return Err(EditError::Locked);
        }
    }
    set_visibility(db, key, p.published, p.archived, admin_override).await?;
    if admin_override && let Some(required) = p.exam_required {
        super::super::catalogue::courses::set_exam(db, key, required).await?;
    }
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
    let details = if admin_override {
        json!({"linked":true,"admin_override":true})
    } else {
        json!({"linked":true})
    };
    audit(db, "course.run.saved", key, details).await?;
    Ok(true)
}
