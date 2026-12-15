//! Construct API and journal snapshots from a fixed set of authorized facts.
//! Explicit field lists keep later storage-only columns out of responses.
use super::*;

fn timestamp(row: &PgRow, name: &str) -> Result<Option<String>> {
    row.try_get::<Option<&str>, _>(name)?
        .map(instant)
        .transpose()
}

pub(super) type Windows = HashMap<String, (Timestamp, Timestamp)>;

pub(super) async fn windows(db: &mut PgConnection, runs: &[PgRow]) -> Result<Windows> {
    let mut times = Windows::new();
    for page in runs.chunks(256) {
        let keys = page
            .iter()
            .map(|r| r.try_get::<&str, _>("id"))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        crate::invoice_repository::period::bounded_rows(db,sqlx::query(
            "select course_run_id::text,starts_at::text,ends_at::text from private.start_run_times where course_run_id=any($1::text[]::uuid[]) limit $2"
        ).bind(keys),|row|{
            let id:&str=row.try_get("course_run_id")?;
            let start=stamp(row.try_get("starts_at")?)?;
            let end=stamp(row.try_get("ends_at")?)?;
            if let Some(window)=times.get_mut(id){
                window.0=window.0.min(start);
                window.1=window.1.max(end);
            } else {
                times.insert(id.to_owned(),(start,end));
            }
            Ok(())
        }).await?;
    }
    Ok(times)
}

pub(super) fn run(times: &Windows, row: &PgRow) -> Result<Value> {
    let window = times.get(row.try_get::<&str, _>("id")?);
    Ok(json!({
        "id":row.try_get::<&str,_>("id")?,
        "title":row.try_get::<&str,_>("title")?,
        "time_zone":row.try_get::<&str,_>("time_zone")?,
        "organisation_id":row.try_get::<Option<&str>,_>("organisation_id")?,
        "organisation_name":row.try_get::<Option<&str>,_>("organisation_name")?,
        "customer":row.try_get::<bool,_>("customer")?,
        "company_only":row.try_get::<bool,_>("company_only")?,
        "delivery_type":row.try_get::<&str,_>("delivery_type")?,
        "starts_at":window.map(|w|utc(w.0)),
        "ends_at":window.map(|w|utc(w.1)),
        "preparation_deadline":timestamp(row,"preparation_deadline")?,
    }))
}
pub(super) fn policy(row: &PgRow) -> Result<Value> {
    Ok(json!({
        "responsible":row.try_get::<Option<&str>,_>("responsible")?,
        "backup":row.try_get::<Option<&str>,_>("backup")?,
        "responsible_id":row.try_get::<Option<&str>,_>("responsible_id")?,
        "backup_id":row.try_get::<Option<&str>,_>("backup_id")?,
        "version":row.try_get::<Option<i32>,_>("version")?.unwrap_or_default(),
    }))
}
pub(super) fn session(row: &PgRow) -> Result<Value> {
    Ok(json!({
        "id":row.try_get::<&str,_>("id")?,
        "claim_id":row.try_get::<&str,_>("claim_id")?,
        "job_id":row.try_get::<&str,_>("job_id")?,
        "title":row.try_get::<&str,_>("title")?,
        "time_zone":row.try_get::<&str,_>("time_zone")?,
        "delivery_type":row.try_get::<&str,_>("delivery_type")?,
        "starts_at":timestamp(row,"starts_at")?,
        "ends_at":timestamp(row,"ends_at")?,
        "customer":row.try_get::<bool,_>("customer")?,
        "customer_name":row.try_get::<Option<&str>,_>("customer_name")?,
        "location":row.try_get::<Option<&str>,_>("location")?,
        "course_run_id":row.try_get::<Option<&str>,_>("course_run_id")?,
        "course_materials_available":row.try_get::<bool,_>("materials")?,
        "preparation":{
            "materials_ready":row.try_get::<Option<bool>,_>("materials_ready")?.unwrap_or_default(),
            "location_ready":row.try_get::<Option<bool>,_>("location_ready")?.unwrap_or_default(),
            "contact_ready":row.try_get::<Option<bool>,_>("contact_ready")?.unwrap_or_default(),
            "version":row.try_get::<Option<i32>,_>("version")?.unwrap_or_default(),
        }
    }))
}
pub(super) fn settings(row: &PgRow, scope: Facts) -> Result<Value> {
    let mut value = json!({
        "confirmed_schedule":row.try_get::<Option<&str>,_>("confirmed_schedule")?,
        "confirmed_staffing":row.try_get::<Option<&str>,_>("confirmed_staffing")?,
    });
    if matches!(scope, Facts::Account) {
        value["version"] = json!(row.try_get::<i32, _>("version")?);
        value["instruction_version"] = json!(row.try_get::<i32, _>("instruction_version")?);
        for field in ["instructions", "meeting_url"] {
            value[field] = json!(row.try_get::<&str, _>(field)?);
        }
        for field in [
            "materials_required",
            "customer_required",
            "contact_required",
            "agreement_required",
            "instructions_required",
        ] {
            value[field] = json!(row.try_get::<bool, _>(field)?);
        }
        value["preparation_deadline"] = json!(timestamp(row, "preparation_deadline")?);
    }
    Ok(value)
}

pub(super) fn settings_record(row: &PgRow) -> Result<Value> {
    let mut value = settings(row, Facts::Account)?;
    value["course_run_id"] = json!(row.try_get::<&str, _>("course_run_id")?);
    value["confirmed_by"] = json!(row.try_get::<Option<&str>, _>("confirmed_by")?);
    value["confirmed_at"] = json!(timestamp(row, "confirmed_at")?);
    value["updated_at"] = json!(timestamp(row, "updated_at")?);
    Ok(value)
}

fn task(row: &PgRow) -> Result<Value> {
    Ok(json!({
        "id":row.try_get::<&str,_>("id")?,
        "title":row.try_get::<&str,_>("title")?,
        "required":row.try_get::<bool,_>("required")?,
        "responsible_user_id":row.try_get::<&str,_>("responsible_user_id")?,
        "due_at":timestamp(row,"due_at")?,
        "completed_at":timestamp(row,"completed_at")?,
        "version":row.try_get::<i32,_>("version")?,
    }))
}
pub(super) fn task_record(row: &PgRow) -> Result<Value> {
    let mut value = task(row)?;
    value["course_run_id"] = json!(row.try_get::<&str, _>("course_run_id")?);
    value["completed_by"] = json!(row.try_get::<Option<&str>, _>("completed_by")?);
    value["created_at"] = json!(timestamp(row, "created_at")?);
    value["archived_at"] = json!(timestamp(row, "archived_at")?);
    Ok(value)
}

pub(super) async fn details(
    batch: &mut Batch<'_>,
    key: &str,
    a: &Actor,
    view: &mut Value,
) -> Result<()> {
    let mut tasks = Vec::new();
    for row in batch.rows(
        "select id::text,title,required,responsible_user_id::text,responsible_name,
        due_at::text,completed_at::text,version,course_run_id::text as batch_id from private.start_tasks
        where course_run_id=any($1::text[]::uuid[]) order by due_at nulls last,created_at,id limit $2",
        key,
    )
    .await?
    {
        let mut item = task(&row)?;
        item["responsible_name"] = json!(row.try_get::<&str, _>("responsible_name")?);
        item["can_complete"] = json!(a.manager || item["responsible_user_id"] == a.key);
        tasks.push(item);
    }
    view["tasks"] = Value::Array(tasks);
    let mut jobs = Vec::new();
    for row in batch
        .rows(
            "select id::text,title,course_run_id::text as batch_id from private.start_jobs
        where course_run_id=any($1::text[]::uuid[]) order by created_at,id limit $2",
            key,
        )
        .await?
    {
        jobs.push(json!({"id":row.try_get::<&str,_>(0)?,"title":row.try_get::<&str,_>(1)?}));
    }
    view["jobs"] = Value::Array(jobs);
    let mut documents = Vec::new();
    for row in batch.rows("select id::text,name,job_id::text,course_run_id::text as batch_id from private.start_job_files
        where course_run_id=any($1::text[]::uuid[]) and clean_version order by created_at desc,id limit $2",key).await?{
        documents.push(json!({"id":row.try_get::<&str,_>(0)?,"name":row.try_get::<&str,_>(1)?,"job_id":row.try_get::<&str,_>(2)?}));
    }
    view["documents"] = Value::Array(documents);
    Ok(())
}
