//! Task visibility is derived from the verified session. The actor and access
//! flags are never supplied by a client or taken from a saved draft.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments, no_arguments,
    parse_uuid_bytes, period::bounded, records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Company {
    p_organisation_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Task {
    p_task_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Drafts {
    p_course_run_id: Option<String>,
    p_draft_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "default_limit")]
    p_limit: i64,
    #[serde(default)]
    p_state: String,
}
fn default_limit() -> i64 {
    50
}
enum Action {
    Tasks(Page),
    Assignees,
    Detail(String, bool),
    Company(String, bool),
    Drafts(Drafts),
}
pub struct WorkRequest(Action);
impl WorkRequest {
    pub fn parse(path: &str, body: &[u8]) -> Option<Self> {
        let action = match path {
            TASKS => {
                let args: Page = arguments(body)?;
                if !(1..=100).contains(&args.p_limit)
                    || !matches!(
                        args.p_state.as_str(),
                        "" | "open" | "doing" | "done" | "cancelled"
                    )
                {
                    return None;
                }
                match (&args.p_before_at, &args.p_before_id) {
                    (Some(at), Some(id)) => {
                        let cursor = OffsetDateTime::parse(at, &Rfc3339).ok()?;
                        if cursor.nanosecond() % 1000 != 0 || cursor.year() < 1 {
                            return None;
                        }
                        parse_uuid_bytes(id).ok()?;
                    }
                    (None, None) => {}
                    _ => return None,
                }
                Action::Tasks(args)
            }
            ASSIGNEES => {
                no_arguments(body)?;
                Action::Assignees
            }
            DETAIL | CLOSEOUT => {
                let task: Task = arguments(body)?;
                parse_uuid_bytes(&task.p_task_id).ok()?;
                Action::Detail(task.p_task_id, path == CLOSEOUT)
            }
            VENUES | PRESETS => {
                let company: Company = arguments(body)?;
                parse_uuid_bytes(&company.p_organisation_id).ok()?;
                Action::Company(company.p_organisation_id, path == PRESETS)
            }
            DRAFTS => {
                let args: Drafts = arguments(body)?;
                for id in [&args.p_course_run_id, &args.p_draft_id]
                    .into_iter()
                    .flatten()
                {
                    parse_uuid_bytes(id).ok()?;
                }
                Action::Drafts(args)
            }
            _ => return None,
        };
        Some(Self(action))
    }
}
const TASKS: &str = "/rest/v1/rpc/work_tasks";
const ASSIGNEES: &str = "/rest/v1/rpc/training_escalation_assignees";
const DETAIL: &str = "/rest/v1/rpc/training_escalation_detail";
const CLOSEOUT: &str = "/rest/v1/rpc/course_closeout_followup";
const VENUES: &str = "/rest/v1/rpc/training_venue_directory";
const PRESETS: &str = "/rest/v1/rpc/training_operational_presets";
const DRAFTS: &str = "/rest/v1/rpc/training_offer_creator_drafts";
pub const WORK_ROUTES: &[&str] = &[TASKS, ASSIGNEES, DETAIL, CLOSEOUT, VENUES, PRESETS, DRAFTS];
impl Action {
    fn path(&self) -> &'static str {
        match self {
            Self::Tasks(_) => "/rpc/work_tasks",
            Self::Assignees => "/rpc/training_escalation_assignees",
            Self::Detail(_, true) => "/rpc/course_closeout_followup",
            Self::Detail(_, false) => "/rpc/training_escalation_detail",
            Self::Company(_, true) => "/rpc/training_operational_presets",
            Self::Company(_, false) => "/rpc/training_venue_directory",
            Self::Drafts(_) => "/rpc/training_offer_creator_drafts",
        }
    }
}
fn parse_json(text: &str) -> Result<Value, ReadError> {
    serde_json::from_str(text).map_err(|_| ReadError::Invalid)
}
fn text<'a>(row: &'a PgRow, name: &str) -> Result<&'a str, ReadError> {
    Ok(row.try_get(name)?)
}
fn optional<'a>(row: &'a PgRow, name: &str) -> Result<Option<&'a str>, ReadError> {
    Ok(row.try_get(name)?)
}
fn when(row: &PgRow, key: &str) -> Result<Option<String>, ReadError> {
    optional(row, key)?.map(instant).transpose()
}
struct Actor {
    id: String,
    internal: bool,
    courses: bool,
    jobs: bool,
}
async fn assignees(db: &mut PgConnection) -> Result<Value, ReadError> {
    let people:Vec<(String,String)>=bounded(sqlx::query_as("select id::text,display_name from private.work_assignees order by display_name,id limit $1").bind(LIMIT).fetch_all(db).await?)?;
    Ok(Value::Array(
        people
            .into_iter()
            .map(|(id, name)| json!({"id":id,"name":name}))
            .collect(),
    ))
}
pub(super) fn task_json(r: PgRow) -> Result<Value, ReadError> {
    Ok(
        json!({"id":text(&r,"id")?,"title":text(&r,"title")?,"description":text(&r,"description")?,
 "scope":text(&r,"scope")?,"state":text(&r,"state")?,"due_at":when(&r,"due_at")?,"time_zone":text(&r,"time_zone")?,
 "version":r.try_get::<i32,_>("version")?,"creator_id":text(&r,"creator_id")?,"assignee_id":text(&r,"assignee_id")?,
 "assignee_name":text(&r,"display_name")?,"source_message_id":optional(&r,"source_message_id")?,
 "source_room_id":optional(&r,"room_id")?,"created_at":when(&r,"created_at")?,"updated_at":when(&r,"updated_at")?}),
    )
}
macro_rules! task_rows {($condition:literal)=>{concat!("select id::text,title,description,scope,state,due_at::text,time_zone,version,
 creator_id::text,assignee_id::text,display_name,source_message_id::text,room_id::text,created_at::text,updated_at::text
 from private.work_visible t where ",$condition)}}
pub(super) const ONE_TASK: &str = task_rows!("id=$1::text::uuid");
const TASK_ROWS:&str=task_rows!("($1='' or t.state=$1) and ($2::text is null or
 (t.created_at,t.id)<($2::text::timestamptz,$3::text::uuid)) order by t.created_at desc,t.id desc limit $4");
const TEMPLATES: &str = "select id::text,title,shared,items::text,version,archived,creator_id::text
 from private.work_templates order by created_at desc,id limit $1";
async fn tasks(db: &mut PgConnection, actor: &Actor, page: Page) -> Result<Value, ReadError> {
    let rows = sqlx::query(TASK_ROWS)
        .bind(page.p_state)
        .bind(page.p_before_at)
        .bind(page.p_before_id)
        .bind(page.p_limit)
        .fetch_all(&mut *db)
        .await?;
    let mut items = vec![];
    for r in rows {
        items.push(task_json(r)?);
    }
    let mut templates = vec![];
    for r in bounded(
        sqlx::query(TEMPLATES)
            .bind(LIMIT)
            .fetch_all(&mut *db)
            .await?,
    )? {
        let shared: bool = r.try_get("shared")?;
        templates.push(json!({"id":text(&r,"id")?,"title":text(&r,"title")?,"shared":shared,"items":parse_json(text(&r,"items")?)?,
 "version":r.try_get::<i32,_>("version")?,"archived":r.try_get::<bool,_>("archived")?,
 "can_edit":text(&r,"creator_id")?==actor.id&&(!shared||actor.jobs)}));
    }
    let people = if actor.jobs {
        assignees(db).await?
    } else {
        json!([])
    };
    Ok(json!({"can_manage":actor.jobs,"items":items,"assignees":people,"templates":templates}))
}
// A closeout task must not retrieve escalation text or references.
const CLOSEOUT_ROW: &str = "select t.title,t.due_at::text,t.time_zone,t.state,t.version,
        t.creator_id::text,t.assignee_id::text,v.run_id::text
 from private.work_visible t join private.work_closeout v on v.id=t.id where t.id=$1::text::uuid";
const ESCALATION_ROW:&str="select t.title,t.description,t.due_at::text,t.time_zone,t.state,t.version,
        t.creator_id::text,t.assignee_id::text,v.run_id::text
 from private.work_visible t join private.work_escalations v on v.id=t.id where t.id=$1::text::uuid";
async fn detail(
    db: &mut PgConnection,
    actor: &Actor,
    id: String,
    closeout: bool,
) -> Result<Value, ReadError> {
    let r = sqlx::query(if closeout {
        CLOSEOUT_ROW
    } else {
        ESCALATION_ROW
    })
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or(ReadError::Denied)?;
    let allowed =
        actor.jobs || actor.id == text(&r, "creator_id")? || actor.id == text(&r, "assignee_id")?;
    let mut result = json!({"course_run_id":text(&r,"run_id")?,"title":text(&r,"title")?,"due_at":when(&r,"due_at")?,
 "time_zone":text(&r,"time_zone")?,"state":text(&r,"state")?,"version":r.try_get::<i32,_>("version")?,"can_update":allowed});
    if !closeout {
        result["description"] = json!(text(&r, "description")?);
    }
    Ok(result)
}
const VENUE_ROWS:&str="select id::text,revision,details::text,is_default,archived_at::text from private.work_venues v
 where organisation_id=$1::text::uuid order by v.archived_at nulls first,v.details->>'name',v.id limit 500";
const PRESET_ROWS: &str = "select id::text,revision,name,config::text from private.work_presets where organisation_id=$1::text::uuid limit $2";
async fn directory(db: &mut PgConnection, id: String, presets: bool) -> Result<Value, ReadError> {
    let visible: bool = sqlx::query_scalar(
        "select exists(select from private.work_clients where id=$1::text::uuid)",
    )
    .bind(&id)
    .fetch_one(&mut *db)
    .await?;
    if !visible {
        return Err(ReadError::Denied);
    }
    let mut entries = vec![];
    if presets {
        for r in bounded(
            sqlx::query(PRESET_ROWS)
                .bind(id)
                .bind(LIMIT)
                .fetch_all(db)
                .await?,
        )? {
            let name = text(&r, "name")?;
            let key = (None, name.to_lowercase(), None, text(&r, "id")?.to_owned());
            entries.push((key,json!({"id":text(&r,"id")?,"name":name,"config":parse_json(text(&r,"config")?)?,"revision":r.try_get::<i32,_>("revision")?,"archived_at":null})));
        }
    } else {
        for r in sqlx::query(VENUE_ROWS).bind(id).fetch_all(db).await? {
            let details = parse_json(text(&r, "details")?)?;
            let archived = when(&r, "archived_at")?;
            let room = details["room"].as_str().map(str::to_owned);
            let key = (
                optional(&r, "archived_at")?
                    .map(super::period::stamp)
                    .transpose()?,
                details["name"].as_str().unwrap_or_default().to_owned(),
                room,
                text(&r, "id")?.to_owned(),
            );
            entries.push((key,json!({"id":text(&r,"id")?,"details":details,"revision":r.try_get::<i32,_>("revision")?,
 "is_default":r.try_get::<bool,_>("is_default")?,"archived_at":archived})));
        }
    }
    entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Ok(Value::Array(entries.into_iter().map(|(_, v)| v).collect()))
}
macro_rules! draft_rows {
    ($data:literal,$filter:literal) => {
        concat!(
            "select d.id::text,d.revision,d.updated_at::text,d.state,d.job_id::text,
                    d.payload#>>'{values,title}' title,",
            $data,
            " as payload
             from private.work_drafts d
             where d.course_run_id is not distinct from $1::text::uuid and ",
            $filter,
            " order by d.updated_at desc,d.id limit $2"
        )
    };
}

async fn drafts(db: &mut PgConnection, args: Drafts) -> Result<Value, ReadError> {
    // Reserve space for editable drafts before filling the page with created
    // offers. Return that selected page in chronological order as before.
    // Only a targeted read of an editable draft can expose the full payload.
    let (cap, queries) = if args.p_draft_id.is_some() {
        (
            1,
            [
                draft_rows!(
                    "d.payload::text",
                    "d.id=$3::text::uuid and d.state='editing'"
                ),
                draft_rows!("null::text", "d.id=$3::text::uuid and d.state<>'editing'"),
            ],
        )
    } else {
        (
            100,
            [
                draft_rows!("null::text", "d.state='editing'"),
                draft_rows!("null::text", "d.state<>'editing'"),
            ],
        )
    };
    let mut list = Vec::new();
    for query in queries {
        if list.len() == cap {
            break;
        }
        let mut page = sqlx::query(query)
            .bind(args.p_course_run_id.as_deref())
            .bind((cap - list.len()) as i64);
        if let Some(key) = args.p_draft_id.as_deref() {
            page = page.bind(key);
        }
        for r in page.fetch_all(&mut *db).await? {
            let id = text(&r, "id")?;
            let time = super::period::stamp(text(&r, "updated_at")?)?;
            let data = optional(&r, "payload")?.map(parse_json).transpose()?;
            list.push((
                (std::cmp::Reverse(time), id.to_owned()),
                json!({"id":id,"revision":r.try_get::<i32,_>("revision")?,
                    "updated_at":super::period::utc(time),"title":optional(&r,"title")?.unwrap_or_default(),
                    "state":text(&r,"state")?,"job_id":optional(&r,"job_id")?,"payload":data}),
            ));
        }
    }
    list.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Ok(Value::Array(list.into_iter().map(|(_, v)| v).collect()))
}
impl InvoiceRepository {
    pub async fn work(
        &self,
        session: InvoiceSession,
        request: WorkRequest,
    ) -> Result<Vec<u8>, ReadError> {
        let mut tx = self.scoped(&session, false, request.0.path()).await?;
        let (id, internal, courses, jobs): (String, bool, bool, bool) =
            sqlx::query_as("select id::text,internal,courses,jobs from private.work_actor")
                .fetch_optional(&mut *tx)
                .await?
                .ok_or(ReadError::Denied)?;
        let actor = Actor {
            id,
            internal,
            courses,
            jobs,
        };
        let response = match request.0 {
            Action::Tasks(page) => tasks(&mut tx, &actor, page).await?,
            Action::Assignees if actor.internal && actor.courses && actor.jobs => {
                assignees(&mut tx).await?
            }
            Action::Detail(id, closeout) if actor.internal && (!closeout || actor.courses) => {
                detail(&mut tx, &actor, id, closeout).await?
            }
            Action::Company(id, presets) if actor.courses && (!presets || actor.internal) => {
                directory(&mut tx, id, presets).await?
            }
            Action::Drafts(args)
                if actor.internal
                    && actor.jobs
                    && (actor.courses || args.p_course_run_id.is_none()) =>
            {
                drafts(&mut tx, args).await?
            }
            _ => return Err(ReadError::Denied),
        };
        tx.commit().await?;
        serde_json::to_vec(&response).map_err(|_| ReadError::Invalid)
    }
}
