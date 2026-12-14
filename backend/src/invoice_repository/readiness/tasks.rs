//! The run lock precedes its advisory gate and every settings or task write.
use super::*;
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
    payload: String,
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
            payload: payload.to_string(),
        })
    }
    async fn prior(&self, db: &mut PgConnection) -> Result<Option<Value>> {
        let entry:Option<(bool,String)>=sqlx::query_as("select payload=$2::text::jsonb,result::text from private.start_task_requests where request_id=$1::text::uuid").bind(&self.token).bind(&self.payload).fetch_optional(db).await?;
        match entry {
            Some((false, _)) => Err(BAD),
            Some((true, result)) => Ok(Some(json!(result))),
            None => Ok(None),
        }
    }
    async fn record(
        self,
        db: &mut PgConnection,
        key: &str,
        action: &str,
        details: Value,
    ) -> Result<Value> {
        sqlx::query("insert into private.start_task_requests(actor_id,request_id,payload,result) values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::uuid)").bind(self.token).bind(self.payload).bind(key).execute(&mut *db).await?;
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
    sqlx::query("insert into private.start_settings_row(course_run_id) values($1::text::uuid) on conflict do nothing").bind(&run).execute(&mut *db).await?;
    let before:String=sqlx::query_scalar("select to_jsonb(s)::text from private.start_settings_row s where course_run_id=$1::text::uuid for update").bind(&run).fetch_one(&mut *db).await?;
    let before = decode(&before)?;
    if before["version"] != p.p_expected_version {
        return Err(STALE);
    }
    let increment = i32::from(
        before["instructions"] != prefs.instructions
            || before["instructions_required"] != prefs.instructions_required,
    );
    let after:String=sqlx::query_scalar("update private.start_settings_row as s set version=version+1,materials_required=$2,customer_required=$3,contact_required=$4,agreement_required=$5,instructions_required=$6,instruction_version=instruction_version+$7,instructions=$8,meeting_url=$9,preparation_deadline=$10::text::timestamptz,updated_at=clock_timestamp() where course_run_id=$1::text::uuid returning to_jsonb(s)::text")
 .bind(&run).bind(prefs.materials_required).bind(prefs.customer_required).bind(prefs.contact_required).bind(prefs.agreement_required).bind(prefs.instructions_required).bind(increment).bind(prefs.instructions).bind(link).bind(deadline).fetch_one(&mut *db).await?;
    req.record(
        db,
        &run,
        "settings_saved",
        json!({"before":before,"after":decode(&after)?}),
    )
    .await
}
pub(super) async fn save(db: &mut PgConnection, p: Task) -> Result<Value> {
    if !account(db).await?.manager {
        return Err(DENIED);
    }
    let run = id(&p.p_course_run_id)?;
    let task = p.p_task_id.as_deref().map(id).transpose()?;
    let fields: Fields = serde_json::from_value(p.p_payload.clone()).map_err(|_| BAD)?;
    let responsible = id(&fields.responsible_user_id)?;
    let due = time(&fields.due_at)?.map(utc);
    let title = fields.title.trim_matches(' ');
    if !(1..=500).contains(&title.chars().count()) {
        return Err(BAD);
    }
    let req=Request::begin(db,&run,&p.p_request_id,json!({"action":"task_saved","run":run,"task":task,"values":p.p_payload,"version":p.p_expected_version})).await?;
    if let Some(result) = req.prior(db).await? {
        return Ok(result);
    }
    let mut before = Value::Null;
    if let Some(key) = &task {
        let raw:String=sqlx::query_scalar("select to_jsonb(t)::text from private.start_edit_tasks t where id=$1::text::uuid for update").bind(key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        before = decode(&raw)?;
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
    let key = if let Some(key) = task {
        let changed = before["responsible_user_id"] != responsible || before["title"] != title;
        let completed = (!changed)
            .then(|| before["completed_at"].as_str())
            .flatten();
        let owner = (!changed)
            .then(|| before["completed_by"].as_str())
            .flatten();
        let archived = fields
            .archived
            .then(|| before["archived_at"].as_str())
            .flatten();
        sqlx::query("update private.start_edit_tasks set title=$1,responsible_user_id=$2::text::uuid,required=$3,due_at=$4::text::timestamptz,completed_at=$5::text::timestamptz,completed_by=$6::text::uuid,archived_at=case when $7 then coalesce($8::text::timestamptz,clock_timestamp()) end,version=version+1 where id=$9::text::uuid")
 .bind(title).bind(&responsible).bind(fields.required).bind(due).bind(completed).bind(owner).bind(fields.archived).bind(archived).bind(&key).execute(&mut *db).await?;
        key
    } else {
        if p.p_expected_version != 0 || fields.archived {
            return Err(STALE);
        }
        sqlx::query_scalar("insert into private.start_edit_tasks(course_run_id,title,responsible_user_id,required,due_at) values($1::text::uuid,$2,$3::text::uuid,$4,$5::text::timestamptz) returning id::text")
 .bind(&run).bind(title).bind(responsible).bind(fields.required).bind(due).fetch_one(&mut *db).await?
    };
    let after: String = sqlx::query_scalar(
        "select to_jsonb(t)::text from private.start_edit_tasks t where id=$1::text::uuid",
    )
    .bind(&key)
    .fetch_one(&mut *db)
    .await?;
    req.record(
        db,
        &key,
        "task_saved",
        json!({"before":before,"after":decode(&after)?}),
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
        "update private.start_done_tasks set completed_at=clock_timestamp(),completed_by=auth.uid(),version=version+1 where id=$1::text::uuid"
    } else {
        "update private.start_done_tasks set completed_at=null,completed_by=null,version=version+1 where id=$1::text::uuid"
    };
    sqlx::query(sql).bind(&key).execute(&mut *db).await?;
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
