//! The run lock precedes its advisory gate and every settings or task write.
use super::*;
use crate::invoice_repository::learning_remaining::readiness_task_notice;
#[path = "tasks/dao.rs"]
mod dao;
pub(super) use dao::{settings_signatures, task_signatures};
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveReadinessSettingsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Settings {
    p_course_run_id: String,
    p_payload: Value,
    p_expected_version: i32,
    p_request_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveReadinessTaskInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Task {
    p_course_run_id: String,
    p_task_id: Option<String>,
    p_payload: Value,
    p_expected_version: i32,
    p_request_id: String,
}
fn default_true() -> bool {
    true
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CompleteReadinessTaskInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Complete {
    p_task_id: String,
    p_completed: bool,
    p_expected_version: i32,
    p_request_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_status: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    title: String,
    responsible_user_id: String,
    required: bool,
    due_at: Value,
    archived: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preferences {
    materials_required: bool,
    customer_required: bool,
    contact_required: bool,
    agreement_required: bool,
    instructions_required: bool,
    instructions: String,
    meeting_url: String,
    preparation_deadline: Value,
}

struct Request {
    run: String,
    token: String,
    payload: Value,
}
impl Request {
    async fn begin(db: &mut PgConnection, run: &str, token: &str, payload: Value) -> Result<Self> {
        target(db, run).await?;
        dao::lock_run(db, run).await?;
        Ok(Self {
            run: run.into(),
            token: id(token)?,
            payload,
        })
    }
    async fn prior(&self, db: &mut PgConnection) -> Result<Option<Value>> {
        let Some(prior) = dao::prior(db, &self.token).await? else {
            return Ok(None);
        };
        if prior.payload != self.payload {
            return Err(BAD);
        }
        Ok(Some(json!(prior.result)))
    }
    async fn record(
        self,
        db: &mut PgConnection,
        key: &str,
        action: &str,
        details: Value,
    ) -> Result<Value> {
        dao::record_request(db, &self.token, &self.payload, key).await?;
        dao::record_event(db, &self.run, action, &details).await?;
        audit(
            db,
            &self.run,
            &format!("course.preparation.{action}"),
            json!({}),
        )
        .await?;
        Ok(json!(key))
    }
}
async fn actor_is_client(db: &mut PgConnection) -> Result<bool> {
    dao::actor_is_client(db).await?.ok_or(DENIED)
}
async fn company_manager_for_run(db: &mut PgConnection, run: &str) -> Result<bool> {
    dao::company_manager_for_run(db, run).await
}
pub(super) async fn settings(db: &mut PgConnection, p: Settings) -> Result<Value> {
    let who = account(db).await?;
    if !who.manager && !actor_is_client(db).await? {
        return Err(DENIED);
    }
    let run = id(&p.p_course_run_id)?;
    let prefs: Preferences = serde_json::from_value(p.p_payload.clone()).map_err(|_| BAD)?;
    let link = prefs.meeting_url.trim_matches(' ');
    if prefs.instructions.chars().count() > 20000 || !link.is_empty() && !secure_url(link) {
        return Err(BAD);
    }
    let deadline = time(&prefs.preparation_deadline)?.map(utc);
    let req = Request::begin(
        db,
        &run,
        &p.p_request_id,
        json!({"action":"settings","run":run,"values":p.p_payload,"version":p.p_expected_version}),
    )
    .await?;
    if !who.manager && !company_manager_for_run(db, &run).await? {
        return Err(DENIED);
    }
    if let Some(result) = req.prior(db).await? {
        return Ok(result);
    }
    dao::settings_insert(db, &run).await?;
    let raw = dao::lock_settings(db, &run).await?;
    let before = facts::settings_record(&raw)?;
    if before["version"] != p.p_expected_version {
        return Err(STALE);
    }
    let increment = i32::from(
        before["instructions"] != prefs.instructions
            || before["instructions_required"] != prefs.instructions_required,
    );
    let instructions = before["instruction_version"]
        .as_i64()
        .and_then(|value| i32::try_from(value).ok())
        .ok_or(INVALID)?
        .checked_add(increment)
        .ok_or(STALE)?;
    let after = dao::settings_update(
        db,
        dao::SettingsUpdateArgs {
            run: &run,
            materials: prefs.materials_required,
            customer: prefs.customer_required,
            contact: prefs.contact_required,
            agreement: prefs.agreement_required,
            required: prefs.instructions_required,
            instruction_version: instructions,
            instructions: prefs.instructions,
            meeting_url: link,
            deadline,
            next: p.p_expected_version.checked_add(1).ok_or(STALE)?,
            expected: p.p_expected_version,
            now: &crate::invoice_repository::period::write_time(),
        },
    )
    .await?
    .ok_or(STALE)?;
    req.record(
        db,
        &run,
        "settings_saved",
        json!({"before":before,"after":facts::settings_record(&after)?}),
    )
    .await
}
pub(super) async fn save(db: &mut PgConnection, p: Task) -> Result<Value> {
    let who = account(db).await?;
    if !who.manager && !actor_is_client(db).await? {
        return Err(DENIED);
    }
    let run = id(&p.p_course_run_id)?;
    let task = p.p_task_id.as_deref().map(id).transpose()?;
    let fields: Fields = serde_json::from_value(p.p_payload.clone()).map_err(|_| BAD)?;
    let responsible = id(&fields.responsible_user_id)?;
    let due_at = time(&fields.due_at)?;
    let due = due_at.map(utc);
    let title = fields.title.trim_matches(' ');
    if !(1..=500).contains(&title.chars().count()) {
        return Err(BAD);
    }
    let req=Request::begin(db,&run,&p.p_request_id,json!({"action":"task_saved","run":run,"task":task,"values":p.p_payload,"version":p.p_expected_version})).await?;
    if !who.manager && !company_manager_for_run(db, &run).await? {
        return Err(DENIED);
    }
    if let Some(result) = req.prior(db).await? {
        return Ok(result);
    }
    let mut before = Value::Null;
    let mut archived = None;
    if let Some(key) = &task {
        let raw = dao::task_record(db, key, true).await?.ok_or(DENIED)?;
        before = facts::task_record(&raw)?;
        if fields.archived {
            archived = Some(
                before["archived_at"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| utc(Timestamp::now())),
            );
        }
        if before["version"] != p.p_expected_version {
            return Err(STALE);
        }
    }
    if !fields.archived || before["responsible_user_id"] != responsible {
        dao::lock_responsible(db, &responsible).await?.ok_or(BAD)?;
    }
    let (key, notify) = if let Some(key) = task {
        let changed = before["responsible_user_id"] != responsible || before["title"] != title;
        let completed = (!changed)
            .then(|| before["completed_at"].as_str())
            .flatten();
        let owner = (!changed)
            .then(|| before["completed_by"].as_str())
            .flatten();
        let notify = !fields.archived
            && completed.is_none()
            && (changed || time(&before["due_at"])? != due_at || !before["archived_at"].is_null());
        let edit = dao::TaskEdit {
            title,
            responsible: &responsible,
            required: fields.required,
            due,
            completed,
            owner,
            archived,
        };
        let next = p.p_expected_version.checked_add(1).ok_or(STALE)?;
        if !dao::update_task(db, &key, edit, next, p.p_expected_version).await? {
            return Err(STALE);
        }
        (key, notify)
    } else {
        if p.p_expected_version != 0 || fields.archived {
            return Err(STALE);
        }
        let key = dao::create_task(db, &run, title, &responsible, fields.required, due).await?;
        (key, true)
    };
    if notify {
        readiness_task_notice(db, &key).await?;
    }
    let after = dao::task_record(db, &key, false)
        .await?
        .ok_or(sqlx::Error::RowNotFound)?;
    req.record(
        db,
        &key,
        "task_saved",
        json!({"before":before,"after":facts::task_record(&after)?}),
    )
    .await
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TaskStatus {
    Prepared,
    Open,
    Cancelled,
}

impl TaskStatus {
    fn resolve(p_status: Option<&str>, p_completed: bool) -> Result<Self> {
        match p_status {
            None => Ok(if p_completed {
                Self::Prepared
            } else {
                Self::Open
            }),
            Some("prepared") => Ok(Self::Prepared),
            Some("open") => Ok(Self::Open),
            Some("cancelled") => Ok(Self::Cancelled),
            Some(_) => Err(BAD),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Prepared => "prepared",
            Self::Open => "open",
            Self::Cancelled => "cancelled",
        }
    }

    fn is_completed(self) -> bool {
        matches!(self, Self::Prepared)
    }
}

pub(super) async fn complete(db: &mut PgConnection, p: Complete) -> Result<Value> {
    account(db).await?;
    let key = id(&p.p_task_id)?;
    let status = TaskStatus::resolve(p.p_status.as_deref(), p.p_completed)?;
    let run = dao::task_run(db, &key).await?.ok_or(DENIED)?;
    let payload = if p.p_status.is_some() {
        json!({
            "action": "task_completed",
            "task": key,
            "completed": status.is_completed(),
            "status": status.as_str(),
            "version": p.p_expected_version,
        })
    } else {
        json!({
            "action": "task_completed",
            "task": key,
            "completed": p.p_completed,
            "version": p.p_expected_version,
        })
    };
    let req = Request::begin(db, &run, &p.p_request_id, payload).await?;
    let (version, archived, previous) =
        dao::lock_completion(db, &key, &run).await?.ok_or(DENIED)?;
    if let Some(result) = req.prior(db).await? {
        return Ok(result);
    }
    if version != p.p_expected_version {
        return Err(STALE);
    }
    let next = version.checked_add(1).ok_or(STALE)?;
    let now = Timestamp::now().to_string();
    let state = match status {
        TaskStatus::Prepared => dao::CompletionState::Prepared(now),
        TaskStatus::Open => dao::CompletionState::Open,
        TaskStatus::Cancelled => dao::CompletionState::Cancelled(now),
    };
    if !dao::complete_task(db, &key, next, version, state).await? {
        return Err(STALE);
    }
    req.record(
        db,
        &key,
        "task_completed",
        json!({
            "task_id": key,
            "completed": status.is_completed(),
            "status": status.as_str(),
            "previous_archived": archived,
            "previous_completed_at": previous.as_deref().map(instant).transpose()?,
        }),
    )
    .await
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "AcknowledgeCourseInstructionsInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Instructions {
    p_course_run_id: String,
    p_instruction_version: i32,
    p_request_id: String,
    #[serde(default = "default_true")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    p_confirmed: bool,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    pub p_lecturer_id: Option<String>,
}
pub(super) async fn acknowledge(db: &mut PgConnection, p: Instructions) -> Result<Value> {
    let who = account(db).await?;
    if !who.lecturer && !who.manager {
        return Err(DENIED);
    }
    let lecturer = super::confirmations::target_lecturer(&who, p.p_lecturer_id.as_deref())?;
    if !who.lecturer && lecturer == who.key {
        return Err(DENIED);
    }
    let run = id(&p.p_course_run_id)?;
    let version = p.p_instruction_version;
    let action = if p.p_confirmed {
        "instructions_acknowledged"
    } else {
        "instructions_reopened"
    };
    let payload = if p.p_lecturer_id.is_some() {
        json!({"action":action,"run":run,"version":version,"lecturer_id":lecturer})
    } else {
        json!({"action":action,"run":run,"version":version})
    };
    let req = Request::begin(db, &run, &p.p_request_id, payload).await?;
    if !dao::has_allocation(db, &run, &lecturer).await? {
        return Err(DENIED);
    }
    if let Some(result) = req.prior(db).await? {
        return Ok(result);
    }
    let instructions = dao::instructions(db, version)
        .await?
        .ok_or(ReadError::Conflict)?;
    let event_details = if p.p_lecturer_id.is_some() {
        json!({"instruction_version":version,"lecturer_id":lecturer})
    } else {
        json!({"instruction_version":version})
    };
    if p.p_confirmed {
        if instructions.trim().is_empty() {
            return Err(ReadError::Conflict);
        }
        let key = if let Some(row) = dao::ack_receipt(db, version, &lecturer).await? {
            row
        } else {
            dao::insert_ack_receipt(db, &run, version, &lecturer).await?
        };
        req.record(db, &key, action, event_details).await
    } else {
        let key = if let Some(row) = dao::ack_receipt(db, version, &lecturer).await? {
            dao::delete_ack_receipt(db, &row, version).await?;
            row
        } else {
            run.clone()
        };
        req.record(db, &key, action, event_details).await
    }
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TrainingIssueAckInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Issue {
    p_run_id: String,
    p_issue: String,
    p_fingerprint: String,
    p_acknowledged: bool,
}
pub(super) async fn check_issue(
    db: &mut PgConnection,
    run: &str,
    issue: &str,
    fingerprint: &str,
) -> Result<()> {
    if !matches!(
        issue,
        "staffing" | "delivery" | "agreement" | "qualification" | "preparation"
    ) || fingerprint.len() != 32
        || !fingerprint
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(BAD);
    }
    target(db, run).await?;
    dao::lock_check_run(db).await?;
    Ok(())
}
pub(super) async fn issue(db: &mut PgConnection, p: Issue) -> Result<Value> {
    let run = id(&p.p_run_id)?;
    check_issue(db, &run, &p.p_issue, &p.p_fingerprint).await?;
    if p.p_acknowledged {
        let existing = dao::check_receipt(db, &p.p_issue).await?;
        if let Some(saved) = existing {
            if saved != p.p_fingerprint {
                dao::update_check_receipt(db, &p.p_issue, &p.p_fingerprint, &utc(Timestamp::now()))
                    .await?;
            }
        } else {
            dao::insert_check_receipt(db, &run, &p.p_issue, &p.p_fingerprint).await?;
        }
    } else {
        dao::delete_check_receipt(db, &p.p_issue, &p.p_fingerprint).await?;
    }
    Ok(json!(true))
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "EscalateTrainingIssueInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Escalate {
    p_run_id: String,
    p_issue: String,
    p_fingerprint: String,
    p_from: String,
    p_until: String,
    p_assignee_id: String,
    p_due_at: String,
    p_reason: String,
    p_organisation_id: Option<String>,
    p_topic_id: Option<String>,
}
async fn escalated(db: &mut PgConnection, p: &Escalate) -> Result<Option<Value>> {
    let rows = dao::escalations(db, &p.p_issue).await?;
    let mut done = None;
    for r in rows {
        let state: &str = r.try_get("state")?;
        let due = r
            .try_get::<Option<&str>, _>("due_at")?
            .map(instant)
            .transpose()?;
        let detail = json!({"id":r.try_get::<&str,_>("id")?,"state":state,"due_at":due,"assignee":r.try_get::<&str,_>("display_name")?});
        if matches!(state, "open" | "doing") {
            return Ok(Some(detail));
        }
        if state == "done" && r.try_get::<&str, _>("fingerprint")? == p.p_fingerprint {
            done = Some(detail);
        }
    }
    Ok(done)
}
pub(super) async fn escalate(db: &mut PgConnection, p: Escalate) -> Result<Value> {
    use super::super::training;
    let run = id(&p.p_run_id)?;
    let assignee = id(&p.p_assignee_id)?;
    let due: Timestamp = p.p_due_at.parse().map_err(|_| BAD)?;
    let reason = p.p_reason.trim();
    if !(3..=1000).contains(&reason.chars().count()) {
        return Err(BAD);
    }
    check_issue(db, &run, &p.p_issue, &p.p_fingerprint).await?;
    dao::advisory_lock(db, format!("training-escalation:{run}:{}", p.p_issue)).await?;
    if let Some(task) = escalated(db, &p).await? {
        return Ok(task);
    }
    let range=training::TrainingRequest::parse(json!({"p_from":p.p_from,"p_until":p.p_until,"p_organisation_id":p.p_organisation_id,"p_topic_id":p.p_topic_id}).to_string().as_bytes()).ok_or(BAD)?;
    let facts = training::issues(db, range).await?;
    let item = facts["issues"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .find(|row| {
            row["run_id"] == run
                && row["code"] == p.p_issue
                && row["fingerprint"] == p.p_fingerprint
        })
        .ok_or(STALE)?;
    let a = actor(db).await?;
    if due <= a.now || due > time(&item["starts_at"])?.ok_or(INVALID)? {
        return Err(BAD);
    }
    let title: String = item["title"]
        .as_str()
        .ok_or(INVALID)?
        .chars()
        .take(200)
        .collect();
    let task=work_edit::save(db,work_edit::Save::new(json!({"title":title,"description":reason,"scope":"operations","state":"open","assignee_id":assignee,"due_at":utc(due),"time_zone":a.zone,"source_message_id":null}))?).await?;
    let key = task["id"].as_str().ok_or(INVALID)?;
    dao::save_escalation(db, &run, &p.p_issue, &p.p_fingerprint, key).await?;
    escalated(db, &p).await?.ok_or(STALE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_status_resolves_legacy_bool_and_three_state_values() {
        assert_eq!(
            TaskStatus::resolve(None, true).unwrap(),
            TaskStatus::Prepared
        );
        assert_eq!(TaskStatus::resolve(None, false).unwrap(), TaskStatus::Open);
        assert_eq!(
            TaskStatus::resolve(Some("prepared"), false).unwrap(),
            TaskStatus::Prepared
        );
        assert_eq!(
            TaskStatus::resolve(Some("open"), true).unwrap(),
            TaskStatus::Open
        );
        assert_eq!(
            TaskStatus::resolve(Some("cancelled"), false).unwrap(),
            TaskStatus::Cancelled
        );
        assert!(matches!(
            TaskStatus::resolve(Some("invalid"), true),
            Err(BAD)
        ));
    }

    #[test]
    fn complete_and_instructions_keep_backward_compatible_defaults() {
        let complete: Complete = serde_json::from_value(json!({
            "p_task_id": "00000000-0000-0000-0000-000000000001",
            "p_completed": true,
            "p_expected_version": 1,
            "p_request_id": "00000000-0000-0000-0000-000000000002",
        }))
        .unwrap();
        assert!(complete.p_status.is_none());

        let ack: Instructions = serde_json::from_value(json!({
            "p_course_run_id": "00000000-0000-0000-0000-000000000001",
            "p_instruction_version": 1,
            "p_request_id": "00000000-0000-0000-0000-000000000002",
        }))
        .unwrap();
        assert!(ack.p_confirmed);
    }
}
