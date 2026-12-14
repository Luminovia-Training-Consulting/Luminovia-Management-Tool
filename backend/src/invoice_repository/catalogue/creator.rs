//! Saved course planning. Keep a draft visible before a run has been
//! created. The index carries only its summary, the selected draft its data.
use super::*;
use crate::invoice_repository::records::instant;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Template {
    p_template_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Copy {
    p_id: String,
    p_title: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selector {
    p_draft_id: Option<String>,
}
pub(super) async fn budget(db: &mut PgConnection, p: Template) -> Result<Value> {
    let row=sqlx::query("select amount::text,currency,rate_unit from private.creator_budget where id=$1::text::uuid")
 .bind(id(&p.p_template_id)?).fetch_optional(db).await?;
    row.as_ref()
        .map(courses::planning_budget)
        .transpose()
        .map(Option::unwrap_or_default)
}
async fn lock_actor(db: &mut PgConnection) -> Result<PgRow> {
    sqlx::query("select singleton from private.exam_lock_installation for share")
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
    sqlx::query("select manager,internal,enquiries from private.creator_actor")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn copy(db: &mut PgConnection, p: Copy) -> Result<Value> {
    let source = id(&p.p_id)?;
    let title = p.p_title.trim();
    if title.is_empty() || title.contains('\0') || title.chars().count() > 200 {
        return Err(BAD);
    }
    if !flag(&lock_actor(db).await?, "manager")? {
        return Err(DENIED);
    }
    sqlx::query("select id from private.creator_copy_templates where id=$1::text::uuid for share")
        .bind(&source)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    let target:String=sqlx::query_scalar("insert into private.creator_copy_templates(id,title,description,syllabus,prerequisites,building_block_id,building_block_source_id,owner_organisation_id,exam_required)
 select gen_random_uuid(),$2,description,syllabus,prerequisites,building_block_id,building_block_source_id,owner_organisation_id,exam_required from private.creator_copy_templates where id=$1::text::uuid returning id::text")
 .bind(&source).bind(title).fetch_one(&mut *db).await?;
    sqlx::query("insert into private.creator_copy_topics(template_id,topic_id) select $2::text::uuid,topic_id from private.creator_copy_topics where template_id=$1::text::uuid")
 .bind(&source).bind(&target).execute(&mut *db).await?;
    sqlx::query("insert into private.creator_copy_audit(actor_id,action,resource_id,details) values(auth.uid(),'course.template.duplicated',$1::text::uuid,$2::text::jsonb)")
 .bind(&target).bind(json!({"source":source}).to_string()).execute(db).await?;
    Ok(Value::String(target))
}
fn receipt(r: &PgRow) -> Result<Value> {
    let title = r
        .try_get::<Option<&str>, _>("title")?
        .unwrap_or_default()
        .trim();
    let source = r
        .try_get::<Option<&str>, _>("source_title")?
        .or(r.try_get::<Option<&str>, _>("course_title")?)
        .unwrap_or_default();
    let payload = r
        .try_get::<Option<&str>, _>("data")?
        .map(serde_json::from_str::<Value>)
        .transpose()
        .map_err(|_| INVALID)?;
    Ok(
        json!({"id":text(r,"id")?,"revision":r.try_get::<i32,_>("revision")?,"updated_at":instant(text(r,"updated_at")?)?,
 "title":if title.is_empty(){source}else{title},"from_enquiry":r.try_get::<Option<&str>,_>("enquiry_id")?.is_some(),"state":text(r,"state")?,
 "course_run_id":r.try_get::<Option<&str>,_>("course_run_id")?,"next_action":r.try_get::<Option<&str>,_>("next_action")?,"payload":payload}),
    )
}
const SUMMARY:&str="select d.id::text,revision,updated_at::text,state,course_run_id::text,next_action,enquiry_id::text,enquiry_version,course_organisation::text,
 payload#>>'{content,title}' title,source_title,course_title,case when $1::text is not null and state='editing' then payload::text end data from private.creator_rows d
 where ($1::text is null or d.id=$1::text::uuid) and state<>'discarded' and (state='editing' or course_run_id is not null)
 order by (state='editing') desc,d.updated_at desc,d.id limit 120";
pub(super) async fn list(db: &mut PgConnection, p: Selector) -> Result<Value> {
    sqlx::query("select id from private.creator_actor")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let key = p.p_draft_id.as_deref().map(id).transpose()?;
    let rows = sqlx::query(SUMMARY).bind(key).fetch_all(db).await?;
    Ok(Value::Array(
        rows.iter().map(receipt).collect::<Result<Vec<_>>>()?,
    ))
}
