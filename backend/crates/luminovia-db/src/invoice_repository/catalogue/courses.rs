mod wire_read_dao;
use super::super::{
    editor, jobs,
    period::{bounded, stamp},
    records::{cents, instant},
};
use super::*;
use records::Record;
use std::collections::BTreeSet;

pub(super) async fn template(db: &mut PgConnection) -> Result<Record> {
    let r = wire_read_dao::template(db).await?.ok_or(DENIED)?;
    let topics = bounded(wire_read_dao::topics(db).await?)?;
    let owner = r.try_get::<Option<&str>, _>("owner_organisation_id")?;
    let live = flag(&r, "live")?;
    let admin = archive::is_admin_or_owner(db).await?;
    let mut editable = vec![];
    if !live || admin {
        editable.extend([
            "title",
            "description",
            "syllabus",
            "prerequisites",
            "topic_ids",
            "exam_required",
            "planning_budget",
            "archived",
        ]);
        if owner.is_none() && !flag(&r, "sourced")? {
            editable.push("owner_organisation_id");
        }
    }
    let budget = planning_budget(&r)?;
    let mut values = json!({"topic_ids":topics,"archived":flag(&r,"archived")?,"owner_organisation_id":owner,"exam_required":flag(&r,"exam_required")?,"planning_budget":budget});
    for k in ["title", "description", "syllabus", "prerequisites"] {
        values[k] = json!(text(&r, k)?);
    }
    Ok(Record {
        editable,
        values,
        dependencies: json!({"live": live, "can_admin_override": live && admin}),
    })
}
async fn offers(db: &mut PgConnection) -> Result<Vec<(String, String, i32)>> {
    bounded(wire_read_dao::offers(db).await?)
}
pub(super) async fn run(db: &mut PgConnection, a: &PgRow, key: &str) -> Result<Record> {
    let r = wire_read_dao::run(db).await?.ok_or(DENIED)?;
    let archived = flag(&r, "archived")?;
    let mut times = vec![];
    let mut future = true;
    let now = Timestamp::now();
    for (start, end) in bounded(wire_read_dao::times(db).await?)? {
        future &= stamp(&start)? > now;
        times.push(json!({"starts_at":instant(&start)?,"ends_at":instant(&end)?}));
    }
    let mut values = json!({"archived":archived,"published":flag(&r,"published")?,"exam_required":r.try_get::<Option<bool>,_>("required")?.unwrap_or_default(),"sessions":times});
    for k in [
        "template_id",
        "organisation_id",
        "time_zone",
        "delivery_type",
        "venue",
        "teaching_language",
    ] {
        values[k] = json!(r.try_get::<Option<&str>, _>(k)?);
    }
    let linked = offers(db).await?;
    let admin = archive::is_admin_or_owner(db).await?;
    let mut editable = vec!["venue"];
    if admin
        || !linked
            .iter()
            .any(|(_, s, _)| matches!(s.as_str(), "published" | "filled"))
    {
        editable.push("archived");
    }
    let jobs = flag(a, "jobs")?;
    if linked.is_empty() {
        editable.extend([
            "template_id",
            "time_zone",
            "delivery_type",
            "sessions",
            "teaching_language",
        ]);
        if !archived
            && !flag(&r, "published")?
            && future
            && crate::invoice_repository::row_dao::catalogue_dependencies()
                .optional(&mut *db)
                .await?
                .is_none()
        {
            editable.push("organisation_id");
        }
    } else if linked.len() == 1 && jobs {
        let (details, schedule, company) = jobs::course_rights(db, &linked[0].0).await?;
        if details {
            editable.extend(["template_id", "time_zone", "delivery_type"]);
        }
        if schedule {
            editable.push("sessions");
        }
        if company {
            editable.push("organisation_id");
        }
    }
    if !archived && flag(&r, "exam_editor")? {
        editable.push("exam_required");
    }
    let mut dependencies = json!({"offers":linked.iter().map(|(id,_,v)|json!([id,v])).collect::<Vec<_>>(),"exam_version":r.try_get::<Option<i32>,_>("version")?.unwrap_or_default()});
    if jobs && !archived && flag(&r, "available")? {
        dependencies["offer_source_revision"] = jobs::course_revision(db, key).await?;
    }
    Ok(Record {
        editable,
        values,
        dependencies,
    })
}
pub(super) async fn lock(
    db: &mut PgConnection,
    kind: &str,
    actor: &str,
    native: &str,
) -> Result<()> {
    if kind == "course_template" {
        crate::invoice_repository::row_dao::catalogue_course_templates()
            .optional(db)
            .await?
            .ok_or(DENIED)?;
    } else {
        crate::invoice_repository::context_dao::Lock::key(format!("job-request:{actor}{native}"))
            .acquire(&mut *db)
            .await?;
        lock_run(db).await?;
    }
    Ok(())
}
pub(in crate::invoice_repository) async fn lock_run(db: &mut PgConnection) -> Result<()> {
    crate::invoice_repository::row_dao::catalogue_course_offers()
        .drain(&mut *db)
        .await?;
    crate::invoice_repository::row_dao::catalogue_course_runs()
        .optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn save(
    db: &mut PgConnection,
    kind: &str,
    key: &str,
    req: &str,
    fields: &BTreeSet<&str>,
    mut v: Value,
) -> Result<()> {
    if kind == "course_template" {
        for name in ["owner_organisation_id", "exam_required", "planning_budget"] {
            if !fields.contains(name) {
                v.as_object_mut().ok_or(INVALID)?.remove(name);
            }
        }
        let live = wire_read_dao::template(db)
            .await?
            .ok_or(DENIED)
            .and_then(|r| flag(&r, "live"))?;
        if live && archive::is_admin_or_owner(db).await? {
            v["p_admin_override"] = json!(true);
        }
        return editor::save_record(db, key, true, v).await;
    }
    let required = v
        .as_object_mut()
        .ok_or(INVALID)?
        .remove("exam_required")
        .ok_or(INVALID)?
        .as_bool()
        .ok_or(INVALID)?;
    if fields.iter().any(|&k| k != "exam_required") {
        if let [(_, _, version)] = offers(db).await?.as_slice() {
            v["expected_job_version"] = json!(version);
            v["job_request_id"] = json!(req);
        }
        editor::save_record(db, key, false, v).await?;
    }
    if fields.contains("exam_required") {
        let version = wire_read_dao::version(db).await?.unwrap_or_default();
        exam(
            db,
            Exam {
                p_run_id: key.to_owned(),
                p_expected_version: version,
                p_required: required,
            },
        )
        .await?;
    }
    Ok(())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Visibility {
    p_id: String,
    p_archived: bool,
    p_published: bool,
}
pub(super) async fn visibility(db: &mut PgConnection, p: Visibility) -> Result<Value> {
    archive::single(db, id(&p.p_id)?, p.p_published, p.p_archived).await?;
    Ok(Value::Null)
}
pub(in crate::invoice_repository) async fn set_visibility(
    db: &mut PgConnection,
    key: &str,
    published: bool,
    archived: bool,
    admin_override: bool,
) -> Result<()> {
    let r = operations_dao::course(db, key).await?.ok_or(DENIED)?;
    if archived
        && !admin_override
        && offers(db)
            .await?
            .iter()
            .any(|(_, s, _)| matches!(s.as_str(), "published" | "filled"))
    {
        return Err(STALE);
    }
    if published && !flag(&r, "scheduled")? {
        return Err(BAD);
    }
    let prior = r.try_get::<Option<String>, _>("archived_at")?;
    let milestone =
        archive::milestone(archived, prior.is_some(), published, flag(&r, "published")?);
    let notice = crate::invoice_repository::schedule_webhooks::visibility(
        flag(&r, "published")?,
        prior.is_some(),
        published,
        archived,
    );
    let date = archived.then(|| prior.unwrap_or_else(|| utc(Timestamp::now())));
    use crate::invoice_repository::schedule_webhooks as webhooks;
    webhooks::arm(db, webhooks::Write::Run).await?;
    crate::invoice_repository::taxonomy::arm(db, TaxonomyWrite::Visibility.signature()).await?;
    if !taxonomy_dao::set_visibility(db, key, published, date).await? {
        return Err(STALE);
    }
    crate::invoice_repository::taxonomy::publication(
        db,
        key,
        matches!(notice, Some(webhooks::Notice::Publish)),
    )
    .await?;
    webhooks::finish_one(db, key, notice).await?;
    audit(
        db,
        key,
        "course.visibility.changed",
        json!({"milestone":milestone}),
    )
    .await
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetCourseExamRequiredInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Exam {
    p_run_id: String,
    p_required: bool,
    p_expected_version: i32,
}

pub(in crate::invoice_repository) async fn set_exam(
    db: &mut PgConnection,
    key: &str,
    required: bool,
) -> Result<()> {
    exam_inner(db, &id(key)?, required, None).await?;
    Ok(())
}

pub(super) async fn exam(db: &mut PgConnection, p: Exam) -> Result<Value> {
    let key = id(&p.p_run_id)?;
    if p.p_expected_version < 0 {
        return Err(BAD);
    }
    exam_inner(db, &key, p.p_required, Some(p.p_expected_version)).await
}

async fn exam_inner(
    db: &mut PgConnection,
    key: &str,
    required: bool,
    expected_version: Option<i32>,
) -> Result<Value> {
    context(db, key).await?;
    let edition = crate::invoice_repository::projection_dao::exam_lock_installation()
        .scalar_optional::<String>(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::exam_lock_profile()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::exam_lock_roles()
        .drain(&mut *db)
        .await?;
    crate::invoice_repository::row_dao::exam_lock_course()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if edition == "internal" {
        premium::platform(db).await?;
    }
    crate::invoice_repository::row_dao::exam_lock_company()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if edition == "internal" {
        crate::invoice_repository::row_dao::exam_lock_premium()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    } else {
        crate::invoice_repository::row_dao::exam_lock_membership()
            .drain(&mut *db)
            .await?;
    }
    let expires = wire_read_dao::editor_expiry(db, key).await?.ok_or(DENIED)?;
    if edition != "internal" && stamp(&expires.ok_or(DENIED)?)? <= Timestamp::now() {
        return Err(DENIED);
    }
    let previous = crate::invoice_repository::projection_dao::exam_lock_settings_for_run_id(key)
        .record_optional::<(i32, bool)>(&mut *db)
        .await?;
    let current_version = previous.map(|v| v.0).unwrap_or_default();
    if let Some(expected) = expected_version {
        if current_version != expected {
            return Err(STALE);
        }
    } else if previous.map(|v| v.1).unwrap_or(false) == required {
        return Ok(json!({"required": required, "version": current_version}));
    }
    let next = current_version.checked_add(1).ok_or(STALE)?;
    let milestone = crate::invoice_repository::course_hooks::Milestone::ExamLockSetting
        .arm(db, required && previous.is_none_or(|v| !v.1))
        .await?;
    use crate::invoice_repository::exam_write_dao as commands;
    if commands::execute(
        db,
        commands::requirement(
            key,
            required,
            next,
            utc(Timestamp::now()),
            previous.is_some(),
        ),
    )
    .await?
        != 1
    {
        return Err(STALE);
    }
    milestone.finish(db, key).await?;
    let result = json!({"required":required,"version":next});
    crate::invoice_repository::journal_dao::exam_lock_audit(db, key, &(result.to_string())).await?;
    Ok(result)
}

pub(super) fn planning_budget(r: &PgRow) -> Result<Value> {
    let mut budget = Value::Null;
    if let Some(amount) = r.try_get::<Option<&str>, _>("amount")? {
        budget = json!({"amount":luminovia_domain::dashboard::money(cents(amount)?).map_err(|_|INVALID)?,"currency":text(r,"currency")?});
        let unit = text(r, "rate_unit")?;
        if unit != "fixed_total" {
            budget["rate_unit"] = json!(unit);
        }
    }
    Ok(budget)
}
