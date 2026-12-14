use super::*;
use crate::invoice_repository::{
    period::{Cursor, bounded, stamp},
    records::instant,
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    p_enquiry_id: String,
}
fn limit() -> i64 {
    40
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    #[serde(default)]
    p_search: String,
    #[serde(default)]
    p_status: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "limit")]
    p_limit: i64,
}
async fn allowed(db: &mut PgConnection, write: bool) -> Result<bool> {
    let r = actor(db, None, write, false).await?;
    if !flag(&r, "companies")? {
        return Err(DENIED);
    }
    flag(&r, "courses")
}
fn optional<'a>(r: &'a PgRow, k: &str) -> Result<Option<&'a str>> {
    Ok(r.try_get(k)?)
}
async fn choices(db: &mut PgConnection, sql: &'static str) -> Result<Vec<Value>> {
    Ok(bounded(
        sqlx::query_as::<_, (String, String)>(sql)
            .fetch_all(db)
            .await?,
    )?
    .into_iter()
    .map(|(id, label)| json!({"id":id,"label":label}))
    .collect())
}
pub(super) async fn options(db: &mut PgConnection, _: account::Empty) -> Result<Value> {
    let convert = allowed(db, false).await?;
    let companies = choices(
        db,
        "select id::text,label from private.intake_clients order by label,id limit 50001",
    )
    .await?;
    let templates = if convert {
        choices(
            db,
            "select id::text,label from private.intake_templates order by label,id limit 50001",
        )
        .await?
    } else {
        vec![]
    };
    let staff = choices(
        db,
        "select id::text,label from private.intake_staff order by label,id limit 50001",
    )
    .await?;
    Ok(json!({"organisations":companies,"templates":templates,"staff":staff,"can_convert":convert}))
}
pub(super) async fn inbox(db: &mut PgConnection, p: Page) -> Result<Value> {
    let status = p.p_status;
    if p.p_search.chars().count() > 200
        || p.p_search.contains('\0')
        || !matches!(
            status.as_str(),
            "" | "received" | "reviewing" | "awaiting_customer" | "converted" | "closed"
        )
    {
        return Err(BAD);
    }
    let mut c = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 100)?;
    allowed(db, false).await?;
    let search = p.p_search.trim().to_lowercase();
    let batch = if search.is_empty() { c.limit + 1 } else { 256 };
    let mut items = Vec::new();
    while items.len() <= c.limit as usize {
        let rows=sqlx::query("select e.id::text,e.payload->>'company_name' company_name,e.payload->>'topic' topic,e.payload->>'email' email,
 e.status,e.version,e.received_at::text,e.updated_at::text,e.responsible_name from private.intake_records e
 where ($1='' or e.status=$1) and ($2::text is null or (e.updated_at,e.id)<($2::text::timestamptz,$3::text::uuid)) order by e.updated_at desc,e.id desc limit $4")
 .bind(&status).bind(&c.at).bind(&c.key).bind(batch).fetch_all(&mut *db).await?;
        for r in &rows {
            let name = text(r, "company_name")?;
            let topic = text(r, "topic")?;
            if !search.is_empty()
                && !format!("{name} {topic} {}", text(r, "email")?)
                    .to_lowercase()
                    .contains(&search)
            {
                continue;
            }
            items.push(json!({"id":text(r,"id")?,"company_name":name,"topic":topic,"status":text(r,"status")?,"version":r.try_get::<i32,_>("version")?,
 "received_at":instant(text(r,"received_at")?)?,"updated_at":instant(text(r,"updated_at")?)?,"responsible_name":optional(r,"responsible_name")?}));
            if items.len() > c.limit as usize {
                break;
            }
        }
        if rows.len() < batch as usize {
            break;
        }
        let last = rows.last().ok_or(INVALID)?;
        c.at = Some(instant(text(last, "updated_at")?)?);
        c.key = Some(text(last, "id")?.into());
    }
    let more = items.len() > c.limit as usize;
    items.truncate(c.limit as usize);
    let cursor = if more {
        items
            .last()
            .map(|r| json!({"at":r["updated_at"],"id":r["id"]}))
    } else {
        None
    };
    Ok(json!({"items":items,"has_more":more,"next_cursor":cursor}))
}
async fn detachable(db: &mut PgConnection, run: &str, org: &str) -> Result<bool> {
    let Some(row)=sqlx::query("select published,enrolled,first_start::text from private.intake_courses where id=$1::text::uuid and organisation_id=$2::text::uuid")
 .bind(run).bind(org).fetch_optional(&mut *db).await? else{return Ok(false)};
    if flag(&row, "published")?
        || flag(&row, "enrolled")?
        || optional(&row, "first_start")?
            .map(stamp)
            .transpose()?
            .is_some_and(|s| s <= Timestamp::now())
    {
        return Ok(false);
    }
    let jobs=bounded(sqlx::query_as::<_,(String,bool)>("select status,assigned from private.intake_jobs where course_run_id=$1::text::uuid limit 50001").bind(run).fetch_all(db).await?)?;
    Ok(jobs
        .iter()
        .all(|(status, assigned)| !assigned && matches!(status.as_str(), "draft" | "archived")))
}
pub(super) async fn detail(db: &mut PgConnection, p: Key) -> Result<Value> {
    let can_convert = allowed(db, false).await?;
    let key = id(&p.p_enquiry_id)?;
    let r=sqlx::query("select payload::text,status,responsible_id::text,organisation_id::text,course_run_id::text,version,received_at::text,updated_at::text from private.intake_records where id=$1::text::uuid")
 .bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let run = optional(&r, "course_run_id")?;
    let org = optional(&r, "organisation_id")?;
    let status = text(&r, "status")?;
    let detach = if let (Some(k), Some(company)) = (run, org)
        && can_convert
        && status == "converted"
    {
        detachable(db, k, company).await?
    } else {
        false
    };
    let history=bounded(sqlx::query("select h.id::text,action,reason,actor_name,h.created_at::text from private.intake_history h where enquiry_id=$1::text::uuid order by h.created_at,h.id limit 50001")
 .bind(&key).fetch_all(db).await?)?.iter().map(|r|Ok(json!({"id":text(r,"id")?,"action":text(r,"action")?,"reason":text(r,"reason")?,"actor_name":optional(r,"actor_name")?,"created_at":instant(text(r,"created_at")?)?}))).collect::<Result<Vec<_>>>()?;
    Ok(
        json!({"id":key,"payload":serde_json::from_str::<Value>(text(&r,"payload")?).map_err(|_|INVALID)?,"status":status,
 "responsible_id":optional(&r,"responsible_id")?,"organisation_id":org,"course_run_id":run,"can_unlink_course":detach,
 "version":r.try_get::<i32,_>("version")?,"received_at":instant(text(&r,"received_at")?)?,"updated_at":instant(text(&r,"updated_at")?)?,"history":history}),
    )
}
