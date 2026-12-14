use super::*;
pub(super) async fn read(db: &mut PgConnection, run: &str) -> Result<Value> {
    let r=sqlx::query("select settings_version,required,schedule_version,title,visible_from::text,starts_at::text,ends_at::text,pass_percent::int,published,results,submitted from private.plan_tool_exam").fetch_optional(db).await?.ok_or(DENIED)?;
    let settings = r
        .try_get::<Option<i32>, _>("settings_version")?
        .unwrap_or(0);
    let version = r.try_get::<Option<i32>, _>("schedule_version")?;
    let mut editable = vec!["required"];
    let schedule = if version.is_some() {
        if !r.try_get::<bool, _>("results")? && !r.try_get::<bool, _>("submitted")? {
            editable.push("schedule");
        }
        json!({"title":r.try_get::<&str,_>("title")?,"visible_from":instant(r.try_get("visible_from")?)?,"starts_at":instant(r.try_get("starts_at")?)?,"ends_at":instant(r.try_get("ends_at")?)?,"pass_percent":r.try_get::<i32,_>("pass_percent")?})
    } else {
        Value::Null
    };
    Ok(
        json!({"id":run,"revision":format!("{settings}:{}",version.unwrap_or_default()),"values":{"required":r.try_get::<Option<bool>,_>("required")?.unwrap_or(false),"schedule":schedule,"results_published":r.try_get::<bool,_>("published")?},"editable":editable}),
    )
}
pub(super) async fn change(
    db: &mut PgConnection,
    run: &str,
    doc: &Value,
    patch: &Value,
) -> Result<()> {
    ensure_keys(patch, &["required", "schedule"])?;
    if patch.get("required").is_some_and(|v| !v.is_boolean()) {
        return Err(BAD);
    }
    let (settings, schedule) = doc["revision"]
        .as_str()
        .and_then(|v| v.split_once(':'))
        .ok_or(INVALID)?;
    let old = &doc["values"];
    if let Some(v) = patch.get("schedule") {
        ensure_keys(
            v,
            &[
                "title",
                "visible_from",
                "starts_at",
                "ends_at",
                "pass_percent",
            ],
        )?;
        if !v["title"].is_string()
            || !v["pass_percent"].as_u64().is_some_and(|n| n <= 999)
            || patch["required"] == false
        {
            return Err(BAD);
        }
        for k in ["visible_from", "starts_at", "ends_at"] {
            timestamp(&v[k])?;
        }
        if *v != old["schedule"] || old["required"] != true {
            call(db,"save_course_exam_schedule",json!({"p_run_id":run,"p_title":v["title"],"p_visible_from":v["visible_from"],"p_starts_at":v["starts_at"],"p_ends_at":v["ends_at"],"p_pass_percent":v["pass_percent"],"p_version":schedule.parse::<i32>().map_err(|_|INVALID)?})).await?;
        }
    } else if patch["required"] != old["required"] {
        call(db,"set_course_exam_required",json!({"p_run_id":run,"p_required":patch["required"],"p_expected_version":settings.parse::<i32>().map_err(|_|INVALID)?})).await?;
    }
    Ok(())
}
