//! Course catalogue and actor-specific workspace assembled in the reader transaction.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes, period::utc,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::HashMap;
pub(super) mod action;
mod detail;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
super::api_routes::api_routes! {
 WORKSPACE_ROUTES,WorkspaceRequest,workspace;
 Catalogue(Catalogue),"my_course_workspaces",false,catalogue;
 Navigation(Navigation),"course_workspace_navigation",false,navigation;
 Entitlement(Run),"course_workspace_entitlement",false,entitlement;
 Workspace(Detail),"course_workspace",false,detail::load;
 Change(action::Input),"course_workspace_action",true,action::execute;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    p_run_id: String,
}
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Navigation {
    Course {
        p_run_id: String,
        p_include_syllabus: Value,
    },
    Basic(Run),
}
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Detail {
    Browser {
        p_run_id: String,
        p_projection: String,
    },
    Full(Run),
}
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Catalogue {
    Full {},
    Page {
        p_after_starts_at: Option<String>,
        p_after_id: Option<String>,
        p_search: Option<String>,
    },
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn decode(s: String) -> Result<Value> {
    serde_json::from_str(&s).map_err(|_| INVALID)
}
fn flag(row: &Value, k: &str) -> bool {
    row[k] == true
}
fn fields(row: &Value, keys: &str) -> Value {
    Value::Object(
        keys.split_whitespace()
            .map(|k| (k.into(), row[k].clone()))
            .collect(),
    )
}
async fn context(db: &mut PgConnection, run: &str) -> Result<Value> {
    sqlx::query("select set_config('luminovia.workspace_run',$1,true)")
        .bind(id(run)?)
        .execute(&mut *db)
        .await?;
    decode(
        sqlx::query_scalar("select to_jsonb(c)::text from private.ws_course_scope c")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?,
    )
}
async fn entitlement(db: &mut PgConnection, p: Run) -> Result<Value> {
    Ok(json!({"lms_enabled":context(db,&p.p_run_id).await?["premium"]}))
}
async fn navigation(db: &mut PgConnection, p: Navigation) -> Result<Value> {
    let (run, include) = match p {
        Navigation::Basic(v) => (v.p_run_id, None),
        Navigation::Course {
            p_run_id,
            p_include_syllabus,
        } => (
            p_run_id,
            Some(match p_include_syllabus {
                Value::Bool(b) => b,
                Value::Null => false,
                _ => return Err(BAD),
            }),
        ),
    };
    let c = context(db, &run).await?;
    if !flag(&c, "internal") {
        return Err(DENIED);
    }
    let mut data = json!({"access":fields(&c,"manager teacher learner client staff"),"lms_enabled":c["premium"],"ended":c["ended"],"has_sessions":!c["ends_at"].is_null(),"exam_required":c["exam_required"]});
    if let Some(include) = include {
        data["course"] = fields(&c, "id title time_zone starts_at organisation_name");
        if include {
            data["course"]["syllabus"] = c["syllabus"].clone();
        }
    }
    Ok(data)
}
async fn catalogue(db: &mut PgConnection, p: Catalogue) -> Result<Value> {
    let (compact, at, key, search) = match p {
        Catalogue::Full {} => (false, None, None, None),
        Catalogue::Page {
            p_after_starts_at,
            p_after_id,
            p_search,
        } => (true, p_after_starts_at, p_after_id, p_search),
    };
    let key = key.as_deref().map(id).transpose()?;
    if at.is_some() && key.is_none() {
        return Err(BAD);
    }
    let at = at
        .map(|s| s.parse::<jiff::Timestamp>().map(utc).map_err(|_| BAD))
        .transpose()?;
    let search = search.unwrap_or_default();
    if search.contains('\0') {
        return Err(BAD);
    }
    let rows=sqlx::query_as::<_,(String,String)>(r#"select to_jsonb(item)::text,statement_timestamp()::text from private.ws_catalogue_courses c
 cross join lateral (select c.id,c.title,c.time_zone,c.organisation_name,c.starts_at,c.ends_at,c.instructor_names,c.premium,c.learner,
 case when not $5 then c.description end description,case when not $5 then c.syllabus end syllabus,
 case when not $5 then c.venue end venue,case when not $5 then c.delivery_type end delivery_type) item
 where ($2::text is null or (c.starts_at is null and ($1::text is not null or c.id>$2::text::uuid))
 or c.starts_at<$1::text::timestamptz or (c.starts_at=$1::text::timestamptz and c.id>$2::text::uuid))
 and ($3='' or strpos(lower(c.title),lower($3))>0 or strpos(lower(c.organisation_name),lower($3))>0
 or exists(select from unnest(c.instructor_names) n where strpos(lower(n),lower($3))>0))
 order by c.starts_at desc nulls last,c.id limit $4"#).bind(at).bind(key).bind(search.trim_matches(' ')).bind(if compact{41_i64}else{200}).bind(compact).fetch_all(&mut *db).await?;
    let more = compact && rows.len() > 40;
    let observed = rows
        .first()
        .map(|(_, time)| time.clone())
        .unwrap_or_default();
    let courses = rows
        .into_iter()
        .take(if compact { 40 } else { 200 })
        .map(|(row, _)| decode(row))
        .collect::<Result<Vec<_>>>()?;
    let ids = courses
        .iter()
        .map(|course| course["id"].as_str().ok_or(INVALID))
        .collect::<Result<Vec<_>>>()?;
    let schedules = course_schedules(db, &ids, &observed, !compact).await?;
    let mut items = Vec::with_capacity(courses.len());
    for c in courses {
        let schedule = schedules.get(c["id"].as_str().ok_or(INVALID)?);

        let mut item = fields(
            &c,
            "id title time_zone organisation_name starts_at ends_at instructor_names",
        );
        item["session_count"] = json!(schedule.map_or(0, |row| row.total));
        item["elapsed_session_count"] = json!(schedule.map_or(0, |row| row.elapsed));
        item["lms_enabled"] = c["premium"].clone();
        if !compact {
            for k in ["description", "syllabus", "venue", "delivery_type"] {
                item[k] = c[k].clone();
            }
            item["next_start_at"] = schedule
                .and_then(|row| row.next_start.as_ref())
                .map_or(Value::Null, Clone::clone);
            item["participant"] = c["learner"].clone();
        }
        items.push(item);
    }
    if !compact {
        return Ok(Value::Array(items));
    }
    let next = items
        .last()
        .filter(|_| more)
        .map(|v| json!({"at":v["starts_at"],"id":v["id"]}));
    Ok(json!({"items":items,"next_cursor":next}))
}

#[derive(Default)]
struct Schedule {
    total: usize,
    elapsed: usize,
    next_start: Option<Value>,
}

async fn course_schedules(
    db: &mut PgConnection,
    ids: &[&str],
    observed: &str,
    full: bool,
) -> Result<HashMap<String, Schedule>> {
    let mut schedules = HashMap::<String, Schedule>::new();
    if ids.is_empty() {
        return Ok(schedules);
    }
    let ids: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
    let at = super::period::stamp(observed)?;
    // The compact card does not use start times. Stream just the course
    // key and the end instant and avoid a server sort for that case.
    let query = if full {
        "select course_id::text,ends_at::text,starts_at::text
         from private.ws_catalogue_sessions s where course_id=any($1::text[]::uuid[])
         order by s.course_id,s.starts_at"
    } else {
        "select course_id::text,ends_at::text,null::text from private.ws_catalogue_sessions
         where course_id=any($1::text[]::uuid[])"
    };
    let mut slots = sqlx::query_as::<_, (String, String, Option<String>)>(query)
        .bind(ids)
        .fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| slots.as_mut().poll_next(cx)).await {
        let (course, end, start) = row?;
        let schedule = schedules.entry(course).or_default();
        schedule.total += 1;
        schedule.elapsed += usize::from(super::period::stamp(&end)? <= at);
        if schedule.next_start.is_none()
            && let Some(start) = start
            && super::period::stamp(&start)? > at
        {
            schedule.next_start = Some(Value::String(super::records::instant(&start)?));
        }
    }
    Ok(schedules)
}
