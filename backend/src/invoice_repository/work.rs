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
mod dao;
pub(super) use dao::task;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "WorkOrganisationInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Company {
    p_organisation_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "WorkTaskKeyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Task {
    p_task_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "TrainingOfferCreatorDraftsInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Drafts {
    p_course_run_id: Option<String>,
    p_draft_id: Option<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "WorkTasksPageInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "default_limit")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i64>", optional))]
    p_limit: i64,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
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
    let people = bounded(dao::assignees(db).await?)?;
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
async fn tasks(db: &mut PgConnection, actor: &Actor, page: Page) -> Result<Value, ReadError> {
    let rows = dao::tasks(db, page).await?;
    let mut items = vec![];
    for r in rows {
        items.push(task_json(r)?);
    }
    let mut templates = vec![];
    for r in bounded(dao::templates(db).await?)? {
        let shared: bool = r.try_get("shared")?;
        templates.push(json!({"id":text(&r,"id")?,"title":text(&r,"title")?,"shared":shared,"items":parse_json(text(&r,"items")?)?,
 "version":r.try_get::<i32,_>("version")?,"archived":r.try_get::<bool,_>("archived")?,
 "can_edit":(text(&r,"creator_id")?==actor.id&&!shared)||(shared&&actor.jobs)}));
    }
    let people = if actor.jobs {
        assignees(db).await?
    } else {
        json!([])
    };
    Ok(json!({"can_manage":actor.jobs,"items":items,"assignees":people,"templates":templates}))
}
async fn detail(
    db: &mut PgConnection,
    actor: &Actor,
    id: String,
    closeout: bool,
) -> Result<Value, ReadError> {
    let r = dao::detail(db, &id, closeout).await?;
    let allowed =
        actor.jobs || actor.id == text(&r, "creator_id")? || actor.id == text(&r, "assignee_id")?;
    let mut result = json!({"course_run_id":text(&r,"run_id")?,"title":text(&r,"title")?,"due_at":when(&r,"due_at")?,
 "time_zone":text(&r,"time_zone")?,"state":text(&r,"state")?,"version":r.try_get::<i32,_>("version")?,"can_update":allowed});
    if !closeout {
        result["description"] = json!(text(&r, "description")?);
    }
    Ok(result)
}
async fn directory(db: &mut PgConnection, id: String, presets: bool) -> Result<Value, ReadError> {
    use super::training::venues;
    venues::company(db, &id).await?;
    let mut entries = Vec::new();
    if presets {
        for (key, revision, name, raw) in bounded(dao::presets(db, &id).await?)? {
            let value = json!({"id":key,"name":name,"config":parse_json(&raw)?,"revision":revision,"archived_at":null});
            entries.push(((None, name.to_lowercase(), None, key), value));
        }
    } else {
        for (key, revision, raw, is_default, at) in venues::directory_rows(db, &id).await? {
            let details = parse_json(&raw)?;
            let archived = at.as_deref().map(instant).transpose()?;
            let sort = (
                at.as_deref().map(super::period::stamp).transpose()?,
                details["name"].as_str().unwrap_or_default().to_owned(),
                details["room"].as_str().map(str::to_owned),
                key,
            );
            let value = json!({"id":sort.3,"details":details,"revision":revision,"is_default":is_default,"archived_at":archived});
            entries.push((sort, value));
        }
    }
    entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Ok(Value::Array(entries.into_iter().map(|(_, v)| v).collect()))
}
async fn drafts(db: &mut PgConnection, args: Drafts) -> Result<Value, ReadError> {
    let rows = dao::drafts(db, args).await?;
    let mut list = Vec::with_capacity(rows.len());
    for r in rows {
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
        let actor = dao::actor(&mut tx).await?;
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
