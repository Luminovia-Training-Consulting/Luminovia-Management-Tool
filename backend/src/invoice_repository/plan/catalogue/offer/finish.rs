use super::*;
pub(super) async fn assignee(
    db: &mut PgConnection,
    v: &Value,
    publish: bool,
) -> Result<Option<String>> {
    let Some(a) = v.get("assignee") else {
        return Ok(None);
    };
    keys(a, "display_name account_id")?;
    let name = a["display_name"].as_str().ok_or(BAD)?.trim_matches(' ');
    if !publish || !(1..=200).contains(&name.chars().count()) {
        return Err(BAD);
    }
    let account = a.get("account_id").map(uuid).transpose()?;
    let ids=sqlx::query_scalar::<_,String>("select id::text from private.plan_cat_lecturers where btrim(display_name)=$1 and ($2::text is null or id=$2::text::uuid) order by id limit 2 for share").bind(name).bind(account).fetch_all(db).await?;
    if ids.len() != 1 {
        return Err(BAD);
    }
    Ok(ids.into_iter().next())
}
async fn step(db: &mut PgConnection, key: &str, purpose: &str) -> Result<String> {
    Ok(sqlx::query_scalar("select md5($1::text)::uuid::text")
        .bind(format!("course-json-offer-{purpose}:{key}"))
        .fetch_one(db)
        .await?)
}
async fn current(db: &mut PgConnection) -> Result<PgRow> {
    sqlx::query("select status::text,lifecycle_version::int,terms_version::int,commissioned from private.plan_cat_job").fetch_optional(db).await?.ok_or(STALE)
}
pub(super) async fn complete(
    db: &mut PgConnection,
    job: &str,
    key: &str,
    edit: Value,
    publish: bool,
    lecturer: Option<String>,
    offer: &Value,
) -> Result<()> {
    sqlx::query("select set_config('luminovia.plan_job',$1,true)")
        .bind(job)
        .execute(&mut *db)
        .await?;
    for (action, purpose, payload) in [
        ("edit", "edit", edit),
        ("published", "publication", json!({})),
    ] {
        if action == "published" {
            components::save(db, job, &offer["training_components"]).await?;
        }
        if action == "edit" && payload == json!({}) || action == "published" && !publish {
            continue;
        }
        let row = current(db).await?;
        if action == "published" && row.try_get::<String, _>("status")? != "draft" {
            continue;
        }
        let version: i32 = row.try_get("lifecycle_version")?;
        let req = step(db, key, purpose).await?;
        call(db,"manage_job_offer",json!({"p_job_id":job,"p_action":action,"p_expected_version":version,"p_request_id":req,"p_payload":payload})).await?;
    }
    if let Some(person) = lecturer {
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0)),set_config('luminovia.plan_lecturer',$1,true)").bind(&person).execute(&mut *db).await?;
        let q = sqlx::query("select version,senior,blocked from private.plan_cat_quote")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(BAD)?;
        if q.try_get::<bool, _>("blocked")? {
            return Err(BAD);
        }
        let row = current(db).await?;
        let mut terms: i32 = row.try_get("terms_version")?;
        if row.try_get("commissioned")? {
            let version: i32 = q.try_get("version")?;
            if !(1..=1999).contains(&version) || !(1..=99999).contains(&terms) {
                return Err(BAD);
            }
            terms = version * 1_000_000 + terms * 10 + if q.try_get("senior")? { 2 } else { 1 };
        }
        let version: i32 = row.try_get("lifecycle_version")?;
        let req = step(db, key, "assignment").await?;
        let result=call(db,"manual_assign_job",json!({"p_job_id":job,"p_lecturer_id":person,"p_terms_version":terms,"p_expected_job_version":version,"p_request_id":req})).await?;
        if result["status"] != "confirmed" {
            return Err(BAD);
        }
    }
    Ok(())
}
