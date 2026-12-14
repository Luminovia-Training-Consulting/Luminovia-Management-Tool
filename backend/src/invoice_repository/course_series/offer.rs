use super::*;
use crate::invoice_repository::{jobs, learning_files, pricing};
pub(super) async fn options(db: &mut PgConnection) -> Result<Value> {
    let mut list = vec![];
    for r in bounded(sqlx::query("select id::text,title,currency from private.copy_offers order by created_at desc,id limit $1").bind(LIMIT).fetch_all(db).await?)?{
 list.push(json!({"id":r.try_get::<&str,_>(0)?,"title":r.try_get::<&str,_>(1)?,"currency":r.try_get::<&str,_>(2)?}));
 }
    Ok(Value::Array(list))
}
pub(super) async fn selected(
    db: &mut PgConnection,
    key: &str,
    requirements: bool,
) -> Result<(Value, Value)> {
    let data: String = sqlx::query_scalar(
        "select to_jsonb(o)::text from private.copy_offers o where id=$1::text::uuid",
    )
    .bind(key)
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
    let mut value = decode(data)?;
    let o = value.as_object_mut().ok_or(INVALID)?;
    o.remove("id");
    o.remove("created_at");
    if o.get("platform_share_per_teaching_day")
        .is_some_and(Value::is_null)
    {
        o.remove("platform_share_per_teaching_day");
    }
    let req = o
        .remove("requirements")
        .filter(|_| requirements)
        .unwrap_or_default();
    Ok((value, req))
}
pub(super) async fn materials(db: &mut PgConnection, source: &str) -> Result<Vec<String>> {
    let mut ids = vec![];
    for row in bounded(sqlx::query("select r.*,r.id::text resource,r.deleted_at::text deleted from private.learning_file_visible r where r.run_id=$1::text::uuid and r.category='material' order by r.id limit $2").bind(source).bind(LIMIT).fetch_all(db).await?)?{
 if learning_files::reusable(&row)?{ids.push(row.try_get("resource")?);if ids.len()>50{return Err(BAD)}}
 }
    Ok(ids)
}
// Only fixed internal routes are supplied here. Each nested command uses its
// own guarded views. On failure the enclosing transaction rolls back.
async fn route(db: &mut PgConnection, name: &'static str) -> Result<()> {
    sqlx::query("select set_config('request.path',$1,true)")
        .bind(name)
        .execute(db)
        .await?;
    Ok(())
}
const COPY: &str = "/rpc/copy_training_course";
pub(super) async fn reuse(db: &mut PgConnection, run: &str, ids: Vec<String>) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    route(db, "/rpc/reuse_course_material").await?;
    for key in ids {
        learning_files::publish::reuse(
            db,
            parse(json!({"p_resource_id":key,"p_target_run_id":run,"p_copy_metadata":true}))?,
        )
        .await?;
    }
    route(db, COPY).await
}
pub(super) async fn create(
    db: &mut PgConnection,
    run: &str,
    mut offer: Value,
    requirements: Value,
) -> Result<()> {
    route(db, "/rpc/create_course_run_job").await?;
    let source = jobs::course_revision(db, run).await?;
    let client: String = sqlx::query_scalar("select gen_random_uuid()::text")
        .fetch_one(&mut *db)
        .await?;
    let mut payload = json!({"source_revision":source,"status":"draft","terms":""});
    for k in [
        "gross_amount",
        "gross_total_amount",
        "currency",
        "rate_unit",
        "capacity",
        "requires_contract",
        "platform_share_per_teaching_day",
    ] {
        if let Some(v) = offer.get(k) {
            payload[k] = v.clone();
        }
    }
    let job=jobs::creation::linked(db,parse(json!({"p_course_run_id":run,"p_client_id":client,"p_payload":payload,"p_platform_percent":offer["platform_percent"]}))?).await?;
    let key = text(&job)?;
    route(db, COPY).await?;
    if requirements.is_object() {
        let version: i32 = sqlx::query_scalar(
            "select lifecycle_version from private.copy_versions where id=$1::text::uuid",
        )
        .bind(key)
        .fetch_one(&mut *db)
        .await?;
        route(db, "/rpc/save_job_matching_requirements").await?;
        jobs::matching::edit(
            db,
            parse(json!({"p_job_id":key,"p_expected_version":version,"p_payload":requirements}))?,
        )
        .await?;
        route(db, COPY).await?;
    }
    if let Some(config) = offer["components"].as_object_mut() {
        let lines = config
            .entry("components")
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or(INVALID)?;
        for line in lines {
            line.as_object_mut().ok_or(INVALID)?.remove("session_rates");
        }
        let version: i32 = sqlx::query_scalar(
            "select terms_version from private.copy_versions where id=$1::text::uuid",
        )
        .bind(key)
        .fetch_one(&mut *db)
        .await?;
        route(db, "/rpc/training_offer_compensation").await?;
        if !sqlx::query_scalar::<_, bool>("select allowed from private.pricing_writer")
            .fetch_one(&mut *db)
            .await?
        {
            return Err(DENIED);
        }
        let result=pricing::offer(db,parse(json!({"p_job_id":key,"p_expected_version":version,"p_action":"save","p_payload":{"configuration":config,"unpaid_breaks":{}}}))?).await?;
        if result.is_null() {
            return Err(DENIED);
        }
        route(db, COPY).await?;
    }
    Ok(())
}
