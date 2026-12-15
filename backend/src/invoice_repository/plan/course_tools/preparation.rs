use super::*;
use jiff::Timestamp;
const SETTINGS: [&str; 6] = [
    "materials_required",
    "customer_required",
    "contact_required",
    "agreement_required",
    "instructions_required",
    "preparation_deadline",
];

pub(super) async fn outline(db: &mut PgConnection, run: &str) -> Result<Value> {
    let course = sqlx::query("select manager,outline_revision from private.plan_tool_scope")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let manager: bool = course.try_get("manager")?;
    let version: Option<i32> = course.try_get("outline_revision")?;
    let observed = Timestamp::now();
    let mut last_end = None;
    crate::invoice_repository::period::bounded_rows(
        db,
        sqlx::query("select ends_at from private.plan_tool_sessions limit $1"),
        |row| {
            let end = crate::invoice_repository::period::stamp(row.try_get("ends_at")?)?;
            last_end = last_end.max(Some(end));
            Ok(())
        },
    )
    .await?;
    let future = last_end.is_some_and(|end| end > observed);
    let mut people = vec![];
    let mut assigned = false;
    let mut own_file = None;
    for r in sqlx::query(
        "select id::text,display_name,own,revision,file_id::text,original_name
         from private.plan_tool_staff order by display_name,id",
    )
    .fetch_all(db)
    .await?
    {
        let own: bool = r.try_get("own")?;
        let file = r.try_get::<Option<&str>, _>("file_id")?;
        if own {
            assigned = true;
            own_file = file.map(str::to_owned);
        }
        let mut person = json!({
            "lecturer_id":r.try_get::<&str,_>("id")?,
            "display_name":r.try_get::<&str,_>("display_name")?,
            "revision":r.try_get::<Option<i32>,_>("revision")?.unwrap_or_default(),
            "can_upload":own&&future
        });
        if let Some(key) = file {
            person["document"] =
                json!({"version_id":key,"name":r.try_get::<&str,_>("original_name")?});
        }
        people.push(person);
    }
    if !assigned && !manager {
        return Err(DENIED);
    }
    let mut values = json!({"can_update":assigned&&future,"outlines":people});
    if let Some(key) = own_file {
        values["version_id"] = json!(key);
    }
    let editable = if assigned && future {
        json!(["version_id"])
    } else {
        json!([])
    };
    Ok(
        json!({"id":run,"revision":version.unwrap_or_default().to_string(),"values":values,"editable":editable}),
    )
}
pub(super) async fn outline_change(
    db: &mut PgConnection,
    run: &str,
    doc: &Value,
    patch: &Value,
) -> Result<()> {
    if doc["values"]["can_update"] != true {
        return Err(DENIED);
    }
    ensure_keys(patch, &["version_id"])?;
    let key = id(patch["version_id"].as_str().ok_or(BAD)?)?;
    call(
        db,
        "save_course_teaching_outline",
        json!({"p_run_id":run,"p_version_id":key,"p_expected_revision":revision(doc)?}),
    )
    .await?;
    Ok(())
}
pub(super) async fn readiness(db: &mut PgConnection, run: &str) -> Result<(Value, Value)> {
    let r=sqlx::query("select version,materials_required,customer_required,contact_required,agreement_required,instructions_required,preparation_deadline::text,meeting_url,instructions from private.plan_tool_readiness").fetch_optional(db).await?.ok_or(DENIED)?;
    let version = r.try_get::<Option<i32>, _>("version")?.unwrap_or_default();
    let mut values = json!({"preparation_deadline":r.try_get::<Option<&str>,_>("preparation_deadline")?.map(instant).transpose()?});
    for field in &SETTINGS[..5] {
        values[*field] = json!(
            r.try_get::<Option<bool>, _>(*field)?
                .unwrap_or(*field != "instructions_required")
        );
    }
    let hidden = json!({"meeting_url":r.try_get::<Option<&str>,_>("meeting_url")?.unwrap_or_default(),"instructions":r.try_get::<Option<&str>,_>("instructions")?.unwrap_or_default()});
    Ok((
        json!({"id":run,"revision":version.to_string(),"values":values,"editable":SETTINGS}),
        hidden,
    ))
}
pub(super) async fn settings(
    db: &mut PgConnection,
    run: &str,
    doc: &Value,
    patch: &Value,
    hidden: Value,
    request: &str,
) -> Result<()> {
    ensure_keys(patch, &SETTINGS)?;
    let mut values = doc["values"].clone();
    for (key, value) in patch.as_object().ok_or(BAD)? {
        if key == "preparation_deadline" {
            if !value.is_null() {
                timestamp(value)?;
            }
        } else if !value.is_boolean() {
            return Err(BAD);
        }
        values[key] = value.clone();
    }
    if values != doc["values"] {
        values["meeting_url"] = hidden["meeting_url"].clone();
        values["instructions"] = hidden["instructions"].clone();
        call(db,"save_readiness_settings",json!({"p_course_run_id":run,"p_expected_version":revision(doc)?,"p_payload":values,"p_request_id":request})).await?;
    }
    Ok(())
}
