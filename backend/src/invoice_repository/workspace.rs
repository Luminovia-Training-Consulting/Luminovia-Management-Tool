//! Course catalogue and actor-specific workspace assembled in the reader transaction.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes, period::utc,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::HashMap;
pub(super) mod action;
pub use action::{certificate_activity_hooks, created_ws_edit_settings_hooks};
mod dao;
mod detail;
pub(super) mod facts;
mod projection;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
pub(super) const REPEAT_QUERY: &str =
    "select id::text,created_at::text,sessions::text from private.ws_repeat_candidates";
pub(super) const DRAW_QUERY: &str = "select request_id::text,positions::int[] from private.ws_pending_draws where attempt_number=$1 limit 2";
pub(super) const PROMPT_QUERY: &str = projection::PROMPTS.query;

// The same attempt must drive the visible questions, draft and scoring.
// Never fall back to an older or future unconsumed pool draw.
async fn active_draw(db: &mut PgConnection, quiz: &Value) -> Result<Option<(String, Vec<i32>)>> {
    if quiz["draw_count"].is_null() {
        return Ok(None);
    }
    let attempts = quiz["attempts"].as_i64().ok_or(INVALID)?;
    let max = quiz["max_attempts"].as_i64().ok_or(INVALID)?;
    if !(1..=10).contains(&max) || !(0..=10).contains(&attempts) {
        return Err(INVALID);
    }
    if attempts >= max {
        return Ok(None);
    }
    let mut draws = sqlx::query_as::<_, (String, Vec<i32>)>(DRAW_QUERY)
        .bind((attempts + 1) as i32)
        .fetch_all(db)
        .await?;
    if draws.len() > 1 {
        return Err(INVALID);
    }
    Ok(draws.pop())
}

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
async fn bind_run(db: &mut PgConnection, run: &str) -> Result<()> {
    local_context!(&mut *db, "workspace_run" => id(run)?).await?;
    Ok(())
}
async fn context(db: &mut PgConnection, run: &str) -> Result<Value> {
    bind_run(db, run).await?;
    facts::course(db, false).await
}
async fn premium(db: &mut PgConnection) -> Result<bool> {
    crate::invoice_repository::projection_dao::ws_course_base()
        .scalar_optional(db)
        .await?
        .ok_or(DENIED)
}
async fn entitlement(db: &mut PgConnection, p: Run) -> Result<Value> {
    bind_run(db, &p.p_run_id).await?;
    Ok(json!({"lms_enabled":premium(db).await?}))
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
    bind_run(db, &run).await?;
    let shape = match include {
        None => &projection::ACCESS,
        Some(false) => &projection::NAVIGATION,
        Some(true) => &projection::SYLLABUS,
    };
    let c = facts::timed(db, shape).await?;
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
    let search =
        crate::invoice_repository::text_case::Case::term(db, search.trim_matches(' ')).await?;
    let projection = facts::catalogue(compact);
    let observed = jiff::Timestamp::now();
    let rows = sqlx::query(projection.query)
        .bind(at)
        .bind(key)
        .bind(search.trim_matches(' '))
        .bind(if compact { 41_i64 } else { 200 })
        .fetch_all(&mut *db)
        .await?;
    let more = compact && rows.len() > 40;
    let courses = rows
        .into_iter()
        .take(if compact { 40 } else { 200 })
        .map(|row| projection.build(&row))
        .collect::<Result<Vec<_>>>()?;
    let ids = courses
        .iter()
        .map(|course| course["id"].as_str().ok_or(INVALID))
        .collect::<Result<Vec<_>>>()?;
    let mut schedules = course_schedules(db, &ids, observed, !compact).await?;
    let mut items = Vec::with_capacity(courses.len());
    for c in courses {
        let schedule = schedules
            .remove(c["id"].as_str().ok_or(INVALID)?)
            .unwrap_or_default();

        let mut item = fields(&c, "id title time_zone organisation_name starts_at");
        item["ends_at"] = schedule_time(schedule.last_end)?;
        item["instructor_names"] = Value::Array(schedule.instructors);
        item["session_count"] = json!(schedule.total);
        item["elapsed_session_count"] = json!(schedule.elapsed);
        item["lms_enabled"] = c["premium"].clone();
        if !compact {
            for k in ["description", "syllabus", "venue", "delivery_type"] {
                item[k] = c[k].clone();
            }
            if item["venue"].is_null() {
                item["venue"] = json!("");
            }
            item["next_start_at"] = schedule_time(schedule.next_start)?;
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
    instructors: Vec<Value>,
    total: usize,
    elapsed: usize,
    next_start: Option<(jiff::Timestamp, String)>,
    last_end: Option<(jiff::Timestamp, String)>,
}

// Preserve the response format and fractional precision of the selected slot.
fn schedule_time(slot: Option<(jiff::Timestamp, String)>) -> Result<Value> {
    match slot {
        Some((_, raw)) => Ok(Value::String(super::records::instant(&raw)?)),
        None => Ok(Value::Null),
    }
}

async fn course_schedules(
    db: &mut PgConnection,
    ids: &[&str],
    at: jiff::Timestamp,
    full: bool,
) -> Result<HashMap<String, Schedule>> {
    let mut schedules = HashMap::<String, Schedule>::new();
    if ids.is_empty() {
        return Ok(schedules);
    }
    // Only fetch names for this page. Filtering uses the same projection
    // before pagination, and a matching name never hides co-instructors.
    {
        let mut names = sqlx::query_as::<_, (String, String)>(
            "select course_id::text,display_name from private.ws_catalogue_teachers
             where course_id=any($1::text[]::uuid[]) order by course_id,display_name",
        )
        .bind(ids)
        .fetch(&mut *db);
        while let Some(row) = std::future::poll_fn(|cx| names.as_mut().poll_next(cx)).await {
            let (course, name) = row?;
            schedules
                .entry(course)
                .or_default()
                .instructors
                .push(Value::String(name));
        }
    }
    // Reduce page-local sessions in one pass, independent of row order.
    // The course start remains the catalogue pagination key.
    let query = if full {
        "select course_id::text,ends_at::text,starts_at::text
         from private.ws_catalogue_sessions where course_id=any($1::text[]::uuid[])"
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
        let finish = super::period::stamp(&end)?;
        schedule.elapsed += usize::from(finish <= at);
        if schedule
            .last_end
            .as_ref()
            .is_none_or(|(last, _)| finish > *last)
        {
            schedule.last_end = Some((finish, end));
        }
        if let Some(start) = start {
            let begin = super::period::stamp(&start)?;
            if begin > at
                && schedule
                    .next_start
                    .as_ref()
                    .is_none_or(|(next, _)| begin < *next)
            {
                schedule.next_start = Some((begin, start));
            }
        }
    }
    Ok(schedules)
}
