use super::super::{
    editor, jobs,
    period::{bounded, stamp},
    records::{cents, instant},
};
use super::*;
use records::Record;
use std::collections::BTreeSet;

pub(super) async fn template(db: &mut PgConnection) -> Result<Record> {
    let r=sqlx::query("select title,description,syllabus,prerequisites,exam_required,archived_at is not null archived,owner_organisation_id::text,
 amount::text,currency,rate_unit,building_block_id is not null or building_block_source_id is not null as sourced,live from private.catalogue_template").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let topics = bounded(
        sqlx::query_scalar::<_, String>(
            "select topic_id::text from private.catalogue_subjects order by topic_id limit 50001",
        )
        .fetch_all(&mut *db)
        .await?,
    )?;
    let owner = r.try_get::<Option<&str>, _>("owner_organisation_id")?;
    let mut editable = vec![];
    if !flag(&r, "live")? {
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
    let mut budget = Value::Null;
    if let Some(amount) = r.try_get::<Option<&str>, _>("amount")? {
        budget = json!({"amount":crate::dashboard::money(cents(amount)?).map_err(|_|INVALID)?,"currency":text(&r,"currency")?});
        let unit = text(&r, "rate_unit")?;
        if unit != "fixed_total" {
            budget["rate_unit"] = json!(unit);
        }
    }
    let mut values = json!({"topic_ids":topics,"archived":flag(&r,"archived")?,"owner_organisation_id":owner,"exam_required":flag(&r,"exam_required")?,"planning_budget":budget});
    for k in ["title", "description", "syllabus", "prerequisites"] {
        values[k] = json!(text(&r, k)?);
    }
    Ok(Record::new(editable, values))
}
async fn offers(db: &mut PgConnection) -> Result<Vec<(String, String, i32)>> {
    Ok(bounded(sqlx::query_as("select id::text,status::text,lifecycle_version from private.catalogue_offers order by id limit 50001").fetch_all(db).await?)?)
}
pub(super) async fn run(db: &mut PgConnection, a: &PgRow, key: &str) -> Result<Record> {
    let r=sqlx::query("select template_id::text,organisation_id::text,time_zone,delivery_type,venue,teaching_language,published,archived_at is not null as archived,required,version,exam_editor,available from private.catalogue_runs").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let archived = flag(&r, "archived")?;
    let mut times = vec![];
    let mut future = true;
    let now = Timestamp::now();
    for (start,end) in bounded(sqlx::query_as::<_,(String,String)>("select starts_at::text,ends_at::text from private.catalogue_times s order by s.starts_at,s.id limit 50001").fetch_all(&mut *db).await?)?{
 future&=stamp(&start)?>now;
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
    let mut editable = vec!["venue"];
    if !linked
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
            && sqlx::query("select id from private.catalogue_dependencies")
                .fetch_optional(&mut *db)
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
        sqlx::query("select id from private.catalogue_course_templates for update")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
    } else {
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("job-request:{actor}{native}"))
            .execute(&mut *db)
            .await?;
        lock_run(db).await?;
    }
    Ok(())
}
pub(in crate::invoice_repository) async fn lock_run(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select id from private.catalogue_course_offers order by id for update")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query("select id from private.catalogue_course_runs for update")
        .fetch_optional(db)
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
        let version =
            sqlx::query_scalar::<_, Option<i32>>("select version from private.catalogue_runs")
                .fetch_one(&mut *db)
                .await?
                .unwrap_or_default();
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
    let key = id(&p.p_id)?;
    actor(db, Some(&key), true, false).await?;
    lock_run(db).await?;
    set_visibility(db, &key, p.p_published, p.p_archived).await?;
    Ok(Value::Null)
}
pub(in crate::invoice_repository) async fn set_visibility(
    db: &mut PgConnection,
    key: &str,
    published: bool,
    archived: bool,
) -> Result<()> {
    let r=sqlx::query("select published,archived_at::text,exists(select from private.catalogue_times) as scheduled from private.catalogue_course_runs where id=$1::text::uuid for update").bind(key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if archived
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
    let milestone = match (archived, prior.is_some(), published, flag(&r, "published")?) {
        (true, false, _, _) => Some("archived"),
        (false, true, _, _) => Some("restored"),
        (_, _, true, false) => Some("published"),
        (_, _, false, true) => Some("unpublished"),
        _ => None,
    };
    let date = archived.then(|| prior.unwrap_or_else(|| utc(Timestamp::now())));
    if sqlx::query("update private.catalogue_course_runs set published=$1,archived_at=$2::text::timestamptz where id=$3::text::uuid")
 .bind(published).bind(date).bind(key).execute(&mut *db).await?.rows_affected()!=1{return Err(STALE)}
    audit(
        db,
        key,
        "course.visibility.changed",
        json!({"milestone":milestone}),
    )
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Exam {
    p_run_id: String,
    p_required: bool,
    p_expected_version: i32,
}

pub(super) async fn exam(db: &mut PgConnection, p: Exam) -> Result<Value> {
    let key = id(&p.p_run_id)?;
    if p.p_expected_version < 0 {
        return Err(BAD);
    }
    context(db, &key).await?;
    let edition = sqlx::query_scalar::<_, String>(
        "select edition::text from private.exam_lock_installation for share",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    sqlx::query("select id from private.exam_lock_profile for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select role from private.exam_lock_roles order by role for share")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query("select id from private.exam_lock_course for no key update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if edition == "internal" {
        premium::platform(db).await?;
    }
    sqlx::query("select id from private.exam_lock_company for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if edition == "internal" {
        sqlx::query("select organisation_id from private.exam_lock_premium for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    } else {
        sqlx::query("select organisation_id from private.exam_lock_membership for share")
            .fetch_all(&mut *db)
            .await?;
    }
    let expires = sqlx::query_scalar::<_, Option<String>>(
        "select expires_at::text from private.exam_editors where id=$1::text::uuid",
    )
    .bind(&key)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if edition != "internal" && stamp(&expires.ok_or(DENIED)?)? <= Timestamp::now() {
        return Err(DENIED);
    }
    let previous = sqlx::query_scalar::<_, i32>(
        "select version from private.exam_lock_settings where run_id=$1::text::uuid for update",
    )
    .bind(&key)
    .fetch_optional(&mut *db)
    .await?;
    if previous.unwrap_or_default() != p.p_expected_version {
        return Err(STALE);
    }
    let next = p.p_expected_version.checked_add(1).ok_or(STALE)?;
    let sql = if previous.is_some() {
        "update private.exam_lock_settings set required=$2,version=$3,updated_by=auth.uid(),updated_at=$4::text::timestamptz where run_id=$1::text::uuid"
    } else {
        "insert into private.exam_lock_settings(run_id,required,version,updated_by,updated_at) values($1::text::uuid,$2,$3,auth.uid(),$4::text::timestamptz)"
    };
    if sqlx::query(sql)
        .bind(&key)
        .bind(p.p_required)
        .bind(next)
        .bind(utc(Timestamp::now()))
        .execute(&mut *db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(STALE);
    }
    let result = json!({"required":p.p_required,"version":next});
    sqlx::query("insert into private.exam_lock_audit(actor_id,action,resource_id,details) values(auth.uid(),'course.exam_requirement_changed',$1::text::uuid,$2::text::jsonb)").bind(key).bind(result.to_string()).execute(db).await?;
    Ok(result)
}
