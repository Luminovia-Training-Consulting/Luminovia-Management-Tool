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
 LTI_ROUTES,LtiRequest,invoke_lti;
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
    sqlx::query("select id::text,manager,teacher,learner,writable from private.lti_placement_scope")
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
    sqlx::query(crate::admin_activity::PLACEMENT_AUDIT)
        .bind(action)
        .bind(run)
        .bind(details.to_string())
        .execute(db)
        .await?;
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
    let registrations = sqlx::query(
        "select t.id::text,title,active,version,target_uri,ags_enabled,pinned,picker,
 has_columns,client_id,login_uri,redirect_uri,nrps_enabled,tool_public_key::text,deep_link_uri
 from private.placement_visible t order by title,t.id",
    )
    .fetch_all(&mut *db)
    .await?;
    let mut tools = Vec::with_capacity(registrations.len());
    let mut resources = std::collections::HashMap::<String, Vec<(String, String, String)>>::new();
    if !registrations.is_empty() {
        for (registration,key,title,uri) in sqlx::query_as::<_,(String,String,String,String)>(
          "select registration_id::text,l.id::text,title,target_uri from private.placement_links l order by l.registration_id,title,l.id"
        ).fetch_all(&mut *db).await?{
            resources.entry(registration).or_default().push((key,title,uri));
        }
    }
    for r in registrations {
        let id = text(&r, "id")?;
        let target = origin(text(&r, "target_uri")?);
        let mut links = Vec::new();
        if target.is_some()
            && let Some(entries) = resources.remove(id)
        {
            for (key, title, uri) in entries {
                if origin(&uri) == target {
                    links.push(json!({"id":key,"title":title}));
                }
            }
        }
        let active = flag(&r, "active")?;
        let grades = flag(&r, "ags_enabled")?;
        let mut item = json!({"id":id,"title":text(&r,"title")?,"active":active,"version":r.try_get::<i32,_>("version")?,
        "view_grades":staff&&(grades||flag(&r,"has_columns")?),
        "can_select":staff&&writable&&active&&flag(&r,"pinned")?&&flag(&r,"picker")?,
        "can_withdraw":staff&&writable,"links":links});
        if manager {
            for key in [
                "client_id",
                "login_uri",
                "redirect_uri",
                "target_uri",
                "deep_link_uri",
            ] {
                item[key] = json!(r.try_get::<Option<&str>, _>(key)?);
            }
            item["nrps_enabled"] = json!(flag(&r, "nrps_enabled")?);
            item["ags_enabled"] = json!(grades);
            item["tool_public_key"] = r
                .try_get::<Option<&str>, _>("tool_public_key")?
                .map(parse)
                .transpose()?
                .unwrap_or(Value::Null);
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
    let columns=sqlx::query("select id::text as item,label,maximum::text from private.placement_columns where ($1::text is null or id>$1::text::uuid) order by id limit $2")
 .bind(after).bind(input.p_limit+1).fetch_all(&mut *db).await?;
    let ids = columns
        .iter()
        .map(|r| text(r, "item"))
        .collect::<Result<Vec<_>>>()?;
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    if !ids.is_empty() {
        let mut grades=sqlx::query_scalar::<_,String>("select line_item_id::text from private.placement_scores where line_item_id=any($1::text[]::uuid[]) and score_ratio is not null")
        .bind(&ids).fetch(&mut *db);
        while let Some(id) = std::future::poll_fn(|cx| grades.as_mut().poll_next(cx)).await {
            *counts.entry(id?).or_default() += 1;
        }
    }
    // Keep the full count in Rust, but only load the first 100 results
    // per column. Preserve the database collation and subject tie-breaker.
    let mut results_by_item = std::collections::BTreeMap::<String, Vec<Value>>::new();
    if !ids.is_empty() {
        let mut rows=sqlx::query("select c.item::text, s.subject_id::text,s.name,s.score_ratio::text,
            s.score_maximum::text,s.grading_progress,s.comment
            from unnest($1::text[]::uuid[]) c(item)
            cross join lateral (select subject_id,name,score_ratio,score_maximum,grading_progress,comment
                from private.placement_scores where line_item_id=c.item
                order by name,subject_id limit 100) s
            order by c.item,s.name,s.subject_id").bind(ids).fetch(&mut *db);
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            let row = row?;
            let results = results_by_item
                .entry(text(&row, "item")?.to_owned())
                .or_default();
            let score = row
                .try_get::<Option<&str>, _>("score_ratio")?
                .map(|ratio| score_value(ratio, text(&row, "score_maximum")?))
                .transpose()?;
            results.push(json!({"subject_id":text(&row,"subject_id")?,"name":row.try_get::<Option<&str>,_>("name")?,"score":score,
                "grading_progress":row.try_get::<Option<&str>,_>("grading_progress")?,"comment":row.try_get::<Option<&str>,_>("comment")?}));
        }
    }
    let mut items = Vec::new();
    for r in columns {
        let item = text(&r, "item")?;
        let graded = counts.get(item).copied().unwrap_or_default();
        let results = results_by_item.remove(item).unwrap_or_default();
        items.push(json!({"id":item,"label":text(&r,"label")?,"maximum":parse(text(&r,"maximum")?)?,"graded":graded,"results":results}))
    }
    Ok(Value::Array(items))
}

// Multiply non-negative numeric fields in decimal before the JSON conversion.
// This avoids rounding both factors to floating point before multiplication.
fn score_value(ratio: &str, maximum: &str) -> Result<Value> {
    fn digits(input: &str) -> Result<(Vec<u32>, usize)> {
        let (whole, frac) = input.split_once('.').unwrap_or((input, ""));
        if whole.is_empty() || whole.len() + frac.len() > 1024 {
            return Err(INVALID);
        }
        let digits = whole
            .chars()
            .chain(frac.chars())
            .rev()
            .map(|ch| ch.to_digit(10).ok_or(INVALID))
            .collect::<Result<Vec<_>>>()?;
        Ok((digits, frac.len()))
    }
    let (a, sa) = digits(ratio)?;
    let (b, sb) = digits(maximum)?;
    let mut product = vec![0_u32; a.len() + b.len()];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            product[i + j] += x * y;
        }
    }
    for i in 0..product.len() - 1 {
        let carry = product[i] / 10;
        product[i] %= 10;
        product[i + 1] += carry;
    }
    let scale = sa + sb;
    while product.len() > scale + 1 && product.last() == Some(&0) {
        product.pop();
    }
    let mut number: String = product
        .into_iter()
        .rev()
        .map(|d| char::from(b'0' + d as u8))
        .collect();
    if scale > 0 {
        number.insert(number.len() - scale, '.');
    }
    parse(&number)
}
