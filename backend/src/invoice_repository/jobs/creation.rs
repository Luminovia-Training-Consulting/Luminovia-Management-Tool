//! Freeze course facts and derive a stable, time-zone independent revision.
//! The digest stays compatible with clients that opened the previous editor.
use super::{
    super::{
        canonical::canonical,
        period::{bounded, stamp},
        training::receipts::epoch,
    },
    *,
};
use sha2::{Digest, Sha256};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Run {
    p_course_run_id: String,
}
pub(super) async fn defaults(db: &mut PgConnection, p: Run) -> Result<Value> {
    authorize(db, Scope::Manager, false).await?;
    source(db, &id(&p.p_course_run_id)?).await
}
async fn source(db: &mut PgConnection, key: &str) -> Result<Value> {
    let r=sqlx::query("select template_id::text,building_block_id::text,building_block_source_id::text,title,description,syllabus,prerequisites,organisation_id::text,customer_name,delivery_type,venue,time_zone,own_lecturers_only,roster from private.creation_source where id=$1::text::uuid")
 .bind(key).fetch_optional(&mut *db).await?.ok_or(BAD)?;
    let topics=bounded(sqlx::query_scalar::<_,String>("select topic_id::text from private.creation_topics where id=$1::text::uuid order by topic_id limit 50001").bind(key).fetch_all(&mut *db).await?)?;
    let mut body = json!({"course_run_id":key,"topic_ids":topics,"customer_name":r.try_get::<Option<&str>,_>("customer_name")?.unwrap_or_default(),"location":r.try_get::<Option<&str>,_>("venue")?});
    for field in [
        "template_id",
        "building_block_id",
        "building_block_source_id",
        "title",
        "description",
        "syllabus",
        "prerequisites",
        "organisation_id",
        "delivery_type",
        "time_zone",
    ] {
        body[field] = json!(r.try_get::<Option<&str>, _>(field)?);
    }
    let mut rows = Vec::new();
    let mut tokens = Vec::new();
    for (slot,start,end) in bounded(sqlx::query_as::<_,(String,String,String)>("select id::text,starts_at::text,ends_at::text from private.creation_times s where course_run_id=$1::text::uuid order by s.starts_at,s.id limit 50001")
 .bind(key).fetch_all(db).await?)?{
 rows.push(json!({"source_course_session_id":slot,"starts_at":instant(&start)?,"ends_at":instant(&end)?}));
 tokens.push(format!("[{}, {}, {}]",json!(slot),epoch(stamp(&start)?),epoch(stamp(&end)?)));
 }
    let dates = if tokens.is_empty() {
        "null".to_owned()
    } else {
        format!("[{}]", tokens.join(", "))
    };
    let encoded = format!(r#"{{"source": {}, "sessions": {dates}}}"#, canonical(&body));
    body["source_revision"] = json!(format!("{:x}", Sha256::digest(encoded.as_bytes())));
    body["sessions"] = Value::Array(rows);
    body["company_only_course"] = json!(r.try_get::<bool, _>("own_lecturers_only")?);
    body["has_company_lecturers"] = json!(r.try_get::<bool, _>("roster")?);
    Ok(body)
}
