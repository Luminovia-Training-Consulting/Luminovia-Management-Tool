//! Task visibility is derived from the verified session. The actor and access
//! flags are never supplied by a client or taken from a saved draft.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments, no_arguments,
    parse_uuid_bytes,
    period::bounded,
    records::{instant, parse_rfc3339},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
mod dao;
pub(super) use dao::task;
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
pub struct WorkTaskRecord {
    pub id: String,
    pub title: String,
    pub description: String,
    pub scope: String,
    pub state: String,
    pub due_at: Option<String>,
    pub time_zone: String,
    pub version: i32,
    pub creator_id: String,
    pub assignee_id: String,
    pub assignee_name: String,
    pub source_message_id: Option<String>,
    pub source_room_id: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
pub struct WorkAssigneeOption {
    pub id: String,
    pub name: String,
}
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
pub struct WorkTemplateRecord {
    pub id: String,
    pub title: String,
    pub shared: bool,
    #[cfg_attr(feature = "ts-bindings", ts(type = "JsonValue"))]
    pub items: Value,
    pub version: i32,
    pub archived: bool,
    pub can_edit: bool,
}
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
pub struct WorkTasksResponse {
    pub can_manage: bool,
    pub items: Vec<WorkTaskRecord>,
    pub assignees: Vec<WorkAssigneeOption>,
    pub templates: Vec<WorkTemplateRecord>,
}
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
pub struct WorkRelatedTaskDetail {
    pub course_run_id: String,
    pub title: String,
    pub due_at: Option<String>,
    pub time_zone: String,
    pub state: String,
    pub version: i32,
    pub can_update: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    pub description: Option<String>,
}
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
                        let cursor = parse_rfc3339(at)?;
                        if cursor.subsec_nanosecond() % 1000 != 0 || at.starts_with("0000") {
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
struct Actor {
    id: String,
    internal: bool,
    courses: bool,
    jobs: bool,
}
async fn assignee_options(db: &mut PgConnection) -> Result<Vec<WorkAssigneeOption>, ReadError> {
    let people = bounded(dao::assignees(db).await?)?;
    Ok(people
        .into_iter()
        .map(|(id, name)| WorkAssigneeOption { id, name })
        .collect())
}
async fn assignees(db: &mut PgConnection) -> Result<Value, ReadError> {
    serde_json::to_value(assignee_options(db).await?).map_err(|_| ReadError::Invalid)
}
fn task_record(r: dao::TaskRow) -> Result<WorkTaskRecord, ReadError> {
    Ok(WorkTaskRecord {
        id: r.id,
        title: r.title,
        description: r.description,
        scope: r.scope,
        state: r.state,
        due_at: r.due_at.as_deref().map(instant).transpose()?,
        time_zone: r.time_zone,
        version: r.version,
        creator_id: r.creator_id,
        assignee_id: r.assignee_id,
        assignee_name: r.display_name,
        source_message_id: r.source_message_id,
        source_room_id: r.room_id,
        created_at: r.created_at.as_deref().map(instant).transpose()?,
        updated_at: r.updated_at.as_deref().map(instant).transpose()?,
    })
}
pub(super) fn task_json(r: dao::TaskRow) -> Result<Value, ReadError> {
    serde_json::to_value(task_record(r)?).map_err(|_| ReadError::Invalid)
}
async fn tasks(db: &mut PgConnection, actor: &Actor, page: Page) -> Result<Value, ReadError> {
    let rows = dao::tasks(db, page).await?;
    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        items.push(task_record(r)?);
    }
    let template_rows = bounded(dao::templates(db).await?)?;
    let mut templates = Vec::with_capacity(template_rows.len());
    for r in template_rows {
        let can_edit = (r.creator_id == actor.id && !r.shared) || (r.shared && actor.jobs);
        templates.push(WorkTemplateRecord {
            id: r.id,
            title: r.title,
            shared: r.shared,
            items: parse_json(&r.items)?,
            version: r.version,
            archived: r.archived,
            can_edit,
        });
    }
    let people = if actor.jobs {
        assignee_options(db).await?
    } else {
        Vec::new()
    };
    serde_json::to_value(WorkTasksResponse {
        can_manage: actor.jobs,
        items,
        assignees: people,
        templates,
    })
    .map_err(|_| ReadError::Invalid)
}
async fn detail(
    db: &mut PgConnection,
    actor: &Actor,
    id: String,
    closeout: bool,
) -> Result<Value, ReadError> {
    let r = dao::detail(db, &id, closeout).await?;
    let allowed = actor.jobs || actor.id == r.creator_id || actor.id == r.assignee_id;
    let result = WorkRelatedTaskDetail {
        course_run_id: r.run_id,
        title: r.title,
        due_at: r.due_at.as_deref().map(instant).transpose()?,
        time_zone: r.time_zone,
        state: r.state,
        version: r.version,
        can_update: allowed,
        description: if closeout { None } else { r.description },
    };
    serde_json::to_value(result).map_err(|_| ReadError::Invalid)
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
        let time = super::period::stamp(&r.updated_at)?;
        let data = r.payload.as_deref().map(parse_json).transpose()?;
        let id = r.id;
        list.push((
            (std::cmp::Reverse(time), id.clone()),
            json!({
                "id": id,
                "revision": r.revision,
                "updated_at": super::period::utc(time),
                "title": r.title.unwrap_or_default(),
                "state": r.state,
                "job_id": r.job_id,
                "payload": data,
            }),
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
