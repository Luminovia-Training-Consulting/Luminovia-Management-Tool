use super::{InvoiceRepository, InvoiceSession, ReadError, arguments, records::instant};
use crate::identifiers::parse_uuid_bytes;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
mod review;
pub(super) mod setup;
mod xapi;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
 LTI_ROUTES,LtiRequest,lti;
 Tools(Run),"course_lti_tools",false,tools;
 Grades(Grades),"course_lti_ags_grades",false,grades;
 Save(setup::Save),"save_course_lti_tool",true,setup::save;
 Advantage(setup::Advantage),"configure_course_lti_advantage",true,setup::advantage;
 Ags(setup::Ags),"configure_course_lti_ags",true,setup::ags;
 Selector(setup::Selector),"configure_course_lti_deep_link",true,setup::selector;
 Review(review::Request),"lti_deep_link_review",true,review::review;
 Delivery(Run),"course_xapi_delivery_monitor",false,xapi::monitor;
 Statements(xapi::Window),"course_xapi_statements",false,xapi::statements;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    p_run_id: String,
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
fn flag(r: &PgRow, k: &str) -> Result<bool> {
    Ok(r.try_get(k)?)
}
fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
async fn scope(
    db: &mut PgConnection,
    run: Option<&str>,
    key: Option<&str>,
    intent: &str,
) -> Result<PgRow> {
    sqlx::query("select set_config('luminovia.placement_run',$1,true),set_config('luminovia.placement_key',$2,true),set_config('luminovia.placement_intent',$3,true)")
 .bind(run.map(id).transpose()?.unwrap_or_default()).bind(key.map(id).transpose()?.unwrap_or_default()).bind(intent).execute(&mut *db).await?;
    sqlx::query("select id::text,manager,teacher,learner,writable from private.placement_scope")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
async fn writer(
    db: &mut PgConnection,
    run: Option<&str>,
    key: &str,
    intent: &str,
) -> Result<String> {
    let r = scope(db, run, Some(key), intent).await?;
    sqlx::query("select id from private.placement_lock_course for no key update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select id from private.placement_lock_actor for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select role from private.placement_lock_roles order by role for share")
        .fetch_all(db)
        .await?;
    Ok(text(&r, "id")?.to_owned())
}
async fn audit(db: &mut PgConnection, run: &str, action: &str, details: Value) -> Result<()> {
    sqlx::query("insert into private.placement_audit(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)")
 .bind(action).bind(run).bind(details.to_string()).execute(db).await?;
    Ok(())
}
pub(super) fn origin(uri: &str) -> Option<String> {
    let u = uri.strip_prefix("https://")?.split('/').next()?;
    let (host, port) = u.split_once(':').map_or((u, None), |(h, p)| (h, Some(p)));
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
        || port
            .is_some_and(|p| !(1..=5).contains(&p.len()) || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    Some(u.to_ascii_lowercase())
}
async fn tools(db: &mut PgConnection, input: Run) -> Result<Value> {
    let c = scope(db, Some(&input.p_run_id), None, "").await?;
    let manager = flag(&c, "manager")?;
    let teacher = flag(&c, "teacher")?;
    let writable = flag(&c, "writable")?;
    let staff = manager || teacher;
    let mut tools = Vec::new();
    for r in sqlx::query(
        "select row_to_json(t)::text data from private.placement_visible t order by title,id",
    )
    .fetch_all(&mut *db)
    .await?
    {
        let t = parse(text(&r, "data")?)?;
        let target = origin(t["target_uri"].as_str().ok_or(INVALID)?);
        let mut links = Vec::new();
        for l in sqlx::query("select id::text,title,target_uri from private.placement_links where registration_id=$1::text::uuid order by title,id")
 .bind(t["id"].as_str().ok_or(INVALID)?).fetch_all(&mut *db).await?{
 if target.is_some() && origin(text(&l,"target_uri")?)==target {links.push(json!({"id":text(&l,"id")?,"title":text(&l,"title")?}))}
 }
        let mut item = json!({"id":t["id"],"title":t["title"],"active":t["active"],"version":t["version"],
 "view_grades":staff&&(t["ags_enabled"]==true||t["has_columns"]==true),
 "can_select":staff&&writable&&t["active"]==true&&t["pinned"]==true&&t["picker"]==true,
 "can_withdraw":staff&&writable,"links":links});
        if manager {
            for key in [
                "client_id",
                "login_uri",
                "redirect_uri",
                "target_uri",
                "nrps_enabled",
                "ags_enabled",
                "tool_public_key",
                "deep_link_uri",
            ] {
                item[key] = t[key].clone();
            }
        }
        tools.push(item)
    }
    Ok(
        json!({"can_manage":manager&&writable,"can_launch":writable&&(teacher||flag(&c,"learner")?),"tools":tools}),
    )
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grades {
    p_registration_id: String,
    p_after: Value,
    p_limit: i32,
}
async fn grades(db: &mut PgConnection, input: Grades) -> Result<Value> {
    if !(1..=20).contains(&input.p_limit) {
        return Err(BAD);
    }
    let after = match input.p_after {
        Value::Null => None,
        Value::String(s) => Some(id(&s)?),
        _ => return Err(BAD),
    };
    scope(db, None, Some(&input.p_registration_id), "").await?;
    let mut items = Vec::new();
    for r in sqlx::query("select id::text as item,label,maximum::text from private.placement_columns where ($1::text is null or id>$1::text::uuid) order by id limit $2")
 .bind(after).bind(input.p_limit+1).fetch_all(&mut *db).await?{
 let item=text(&r,"item")?;
 let graded:i64=sqlx::query_scalar("select count(score_ratio) from private.placement_scores where line_item_id=$1::text::uuid").bind(item).fetch_one(&mut *db).await?;
 let results=sqlx::query_scalar::<_,String>("select row_to_json(g)::text from (select subject_id,name,score_ratio*score_maximum score,grading_progress,comment from private.placement_scores where line_item_id=$1::text::uuid order by name,subject_id limit 100) g").bind(item).fetch_all(&mut *db).await?
 .iter().map(|s|parse(s)).collect::<Result<Vec<_>>>()?;
 items.push(json!({"id":item,"label":text(&r,"label")?,"maximum":parse(text(&r,"maximum")?)?,"graded":graded,"results":results}))
 }
    Ok(Value::Array(items))
}
