//! The run lock precedes its advisory gate and every settings or task write.
use super::*;
use crate::invoice_repository::learning_remaining::readiness_task_notice;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Settings {
    p_course_run_id: String,
    p_payload: Value,
    p_expected_version: i32,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Task {
    p_course_run_id: String,
    p_task_id: Option<String>,
    p_payload: Value,
    p_expected_version: i32,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Complete {
    p_task_id: String,
    p_completed: bool,
    p_expected_version: i32,
    p_request_id: String,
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
        sqlx::query("select id from private.start_task_run where id=$1::text::uuid for share")
            .bind(run)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select pg_advisory_xact_lock(hashtextextended('course-readiness:'||$1,0))")
            .bind(run)
            .execute(db)
            .await?;
        Ok(Self {
            run: run.into(),
            token: id(token)?,
            payload,
        })
    }
    async fn prior(&self, db: &mut PgConnection) -> Result<Option<Value>> {
        let prior:Option<(String,String)>=sqlx::query_as(
            "select payload::text,result::text from private.start_task_requests where request_id=$1::text::uuid"
        ).bind(&self.token).fetch_optional(db).await?;
        let Some((payload, result)) = prior else {
            return Ok(None);
        };
        if decode(&payload)? != self.payload {
            return Err(BAD);
        }
        Ok(Some(json!(result)))
    }
    async fn record(
        self,
        db: &mut PgConnection,
        key: &str,
        action: &str,
        details: Value,
    ) -> Result<Value> {
        sqlx::query("insert into private.start_task_requests(actor_id,request_id,payload,result) values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::uuid)").bind(self.token).bind(self.payload.to_string()).bind(key).execute(&mut *db).await?;
        sqlx::query("insert into private.start_task_events(course_run_id,actor_id,action,details) values($1::text::uuid,auth.uid(),$2,$3::text::jsonb)").bind(&self.run).bind(action).bind(details.to_string()).execute(&mut *db).await?;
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
pub(super) async fn settings(db: &mut PgConnection, p: Settings) -> Result<Value> {
    if !account(db).await?.manager {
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
    if let Some(result) = req.prior(db).await? {
        return Ok(result);
    }
    sqlx::query(crate::activity_facts_sql::SETTINGS_INSERT)
        .bind(&run)
        .execute(&mut *db)
        .await?;
    let raw=sqlx::query("select course_run_id::text,version,materials_required,customer_required,contact_required,agreement_required,instructions_required,instructions,instruction_version,meeting_url,preparation_deadline::text,confirmed_schedule,confirmed_staffing,confirmed_by::text,confirmed_at::text,updated_at::text
        from private.start_settings_row where course_run_id=$1::text::uuid for update")
        .bind(&run).fetch_one(&mut *db).await?;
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
    let after = sqlx::query(crate::activity_facts_sql::SETTINGS_UPDATE)
        .bind(&run)
        .bind(prefs.materials_required)
        .bind(prefs.customer_required)
        .bind(prefs.contact_required)
        .bind(prefs.agreement_required)
        .bind(prefs.instructions_required)
        .bind(instructions)
        .bind(prefs.instructions)
        .bind(link)
        .bind(deadline)
        .bind(p.p_expected_version.checked_add(1).ok_or(STALE)?)
        .bind(p.p_expected_version)
        .bind(crate::invoice_repository::period::write_time())
        .fetch_optional(&mut *db)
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
macro_rules! task_record {
    ($lock:literal) => {
        concat!(
            "select id::text,course_run_id::text,title,responsible_user_id::text,required,
            due_at::text,completed_at::text,completed_by::text,archived_at::text,version,
            created_at::text
            from private.start_edit_tasks where id=$1::text::uuid",
            $lock
        )
    };
}
pub(super) async fn save(db: &mut PgConnection, p: Task) -> Result<Value> {
    if !account(db).await?.manager {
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
    if let Some(result) = req.prior(db).await? {
        return Ok(result);
    }
    let mut before = Value::Null;
    let mut archived = None;
    if let Some(key) = &task {
        let raw = sqlx::query(task_record!(" for update"))
            .bind(key)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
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
        sqlx::query("select id from private.start_edit_people where id=$1::text::uuid for share")
            .bind(&responsible)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(BAD)?;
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
        let updated =
            sqlx::query(crate::invoice_repository::business_activity::UPDATED_START_EDIT_TASKS)
                .bind(title)
                .bind(&responsible)
                .bind(fields.required)
                .bind(due)
                .bind(completed)
                .bind(owner)
                .bind(archived)
                .bind(&key)
                .bind(p.p_expected_version.checked_add(1).ok_or(STALE)?)
                .bind(p.p_expected_version)
                .execute(&mut *db)
                .await?;
        if updated.rows_affected() != 1 {
            return Err(STALE);
        }
        (key, notify)
    } else {
        if p.p_expected_version != 0 || fields.archived {
            return Err(STALE);
        }
        let key: String = sqlx::query_scalar(
            crate::invoice_repository::business_activity::CREATED_START_EDIT_TASKS,
        )
        .bind(&run)
        .bind(title)
        .bind(responsible)
        .bind(fields.required)
        .bind(due)
        .fetch_one(&mut *db)
        .await?;
        (key, true)
    };
    if notify {
        readiness_task_notice(db, &key).await?;
    }
    let after = sqlx::query(task_record!(""))
        .bind(&key)
        .fetch_one(&mut *db)
        .await?;
    req.record(
        db,
        &key,
        "task_saved",
        json!({"before":before,"after":facts::task_record(&after)?}),
    )
    .await
}
pub(super) async fn complete(db: &mut PgConnection, p: Complete) -> Result<Value> {
    account(db).await?;
    let key = id(&p.p_task_id)?;
    let run: String = sqlx::query_scalar(
        "select course_run_id::text from private.start_done_tasks where id=$1::text::uuid",
    )
    .bind(&key)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let req=Request::begin(db,&run,&p.p_request_id,json!({"action":"task_completed","task":key,"completed":p.p_completed,"version":p.p_expected_version})).await?;
    let (version,archived,previous):(i32,bool,Option<String>)=sqlx::query_as("select version,archived_at is not null,completed_at::text from private.start_done_tasks where id=$1::text::uuid and course_run_id=$2::text::uuid for update").bind(&key).bind(&run).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if let Some(result) = req.prior(db).await? {
        return Ok(result);
    }
    if archived || version != p.p_expected_version {
        return Err(STALE);
    }
    let sql = if p.p_completed {
        crate::invoice_repository::business_activity::UPDATED_START_DONE_TASKS
    } else {
        crate::invoice_repository::business_activity::UPDATED_START_DONE_TASKS_2
    };
    let statement = sqlx::query(sql)
        .bind(&key)
        .bind(version.checked_add(1).ok_or(STALE)?)
        .bind(version);
    let statement = if p.p_completed {
        statement.bind(jiff::Timestamp::now().to_string())
    } else {
        statement
    };
    let updated = statement.execute(&mut *db).await?;
    if updated.rows_affected() != 1 {
        return Err(STALE);
    }
    req.record(db,&key,"task_completed",json!({"task_id":key,"completed":p.p_completed,"previous_completed_at":previous.as_deref().map(instant).transpose()?})).await
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Instructions {
    p_course_run_id: String,
    p_instruction_version: i32,
    p_request_id: String,
}
pub(super) async fn acknowledge(db: &mut PgConnection, p: Instructions) -> Result<Value> {
    let who = account(db).await?;
    if !who.lecturer {
        return Err(DENIED);
    }
    let run = id(&p.p_course_run_id)?;
    let version = p.p_instruction_version;
    let req = Request::begin(
        db,
        &run,
        &p.p_request_id,
        json!({"action":"instructions_acknowledged","run":run,"version":version}),
    )
    .await?;
    sqlx::query("select id from private.start_allocations where run_id=$1::text::uuid and lecturer_id=auth.uid() limit 1")
 .bind(&run).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if let Some(result) = req.prior(db).await? {
        return Ok(result);
    }
    let instructions=sqlx::query_scalar::<_,String>("select instructions from private.start_ack_instructions where instruction_version=$1 for share")
 .bind(version).fetch_optional(&mut *db).await?.ok_or(ReadError::Conflict)?;
    if instructions.trim().is_empty() {
        return Err(ReadError::Conflict);
    }
    let key = if let Some(row) = sqlx::query_scalar::<_, String>(
        "select id::text from private.start_ack_receipts where instruction_version=$1",
    )
    .bind(version)
    .fetch_optional(&mut *db)
    .await?
    {
        row
    } else {
        sqlx::query_scalar::<_,String>("insert into private.start_ack_receipts(course_run_id,instruction_version,user_id) values($1::text::uuid,$2,auth.uid()) returning id::text")
 .bind(&run).bind(version).fetch_one(&mut *db).await?
    };
    req.record(
        db,
        &key,
        "instructions_acknowledged",
        json!({"instruction_version":version}),
    )
    .await
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Issue {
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
    sqlx::query("select id from private.training_check_run for no key update")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn issue(db: &mut PgConnection, p: Issue) -> Result<Value> {
    let run = id(&p.p_run_id)?;
    check_issue(db, &run, &p.p_issue, &p.p_fingerprint).await?;
    if p.p_acknowledged {
        let existing = sqlx::query_scalar::<_, String>(
            "select fingerprint from private.training_check_receipts where issue=$1 for update",
        )
        .bind(&p.p_issue)
        .fetch_optional(&mut *db)
        .await?;
        if let Some(saved) = existing {
            if saved != p.p_fingerprint {
                sqlx::query("update private.training_check_receipts set fingerprint=$1,acknowledged_at=$2::text::timestamptz where issue=$3").bind(p.p_fingerprint).bind(utc(Timestamp::now())).bind(p.p_issue).execute(db).await?;
            }
        } else {
            sqlx::query("insert into private.training_check_receipts(actor_id,run_id,issue,fingerprint) values(auth.uid(),$1::text::uuid,$2,$3)").bind(run).bind(p.p_issue).bind(p.p_fingerprint).execute(db).await?;
        }
    } else {
        sqlx::query(
            "delete from private.training_check_receipts where issue=$1 and fingerprint=$2",
        )
        .bind(p.p_issue)
        .bind(p.p_fingerprint)
        .execute(db)
        .await?;
    }
    Ok(json!(true))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Escalate {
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
    let rows=sqlx::query("select t.id::text,t.state,t.due_at::text,t.display_name,x.fingerprint from private.training_check_tasks x join private.work_visible t on t.id=x.task_id and t.scope='operations' where x.issue=$1 order by t.created_at desc,t.id")
 .bind(&p.p_issue).fetch_all(db).await?;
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
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("training-escalation:{run}:{}", p.p_issue))
        .execute(&mut *db)
        .await?;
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
    let changed=sqlx::query("update private.training_check_tasks set task_id=$1::text::uuid where issue=$2 and fingerprint=$3").bind(key).bind(&p.p_issue).bind(&p.p_fingerprint).execute(&mut *db).await?;
    if changed.rows_affected() == 0 {
        sqlx::query("insert into private.training_check_tasks(run_id,issue,fingerprint,task_id) values($1::text::uuid,$2,$3,$4::text::uuid)").bind(run).bind(&p.p_issue).bind(&p.p_fingerprint).bind(key).execute(&mut *db).await?;
    }
    escalated(db, &p).await?.ok_or(STALE)
}
