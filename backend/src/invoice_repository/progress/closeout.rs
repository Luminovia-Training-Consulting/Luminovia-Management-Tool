use super::*;
use crate::invoice_repository::{
    records::instant,
    training::receipts::epoch,
    work::{ONE_TASK, task_json},
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    p_course_run_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Confirm {
    p_course_run_id: String,
    p_review_token: String,
    p_assignees: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "limit")]
    p_limit: i64,
}
fn limit() -> i64 {
    30
}
pub(super) async fn followups(db: &mut PgConnection, input: Page) -> Result<Value> {
    sqlx::query("select id from private.work_actor where internal and courses")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let cursor = Cursor::new(input.p_before_at, input.p_before_id, input.p_limit, 100)?;
    let rows = sqlx::query(
        "select f.id::text,f.title,f.course_title,f.state,f.due_at::text,f.time_zone,f.created_at::text
 from private.progress_followups f
 where ($1::text is null or (f.created_at,f.id)<($1::text::timestamptz,$2::text::uuid))
 order by f.created_at desc,f.id desc limit $3",
    )
    .bind(cursor.at)
    .bind(cursor.key)
    .bind(cursor.limit + 1)
    .fetch_all(db)
    .await?;
    let more = rows.len() > cursor.limit as usize;
    let mut items = Vec::with_capacity(rows.len().min(cursor.limit as usize));
    let mut next = Value::Null;
    for row in rows.iter().take(cursor.limit as usize) {
        let id = text(row, "id")?;
        let due = row
            .try_get::<Option<&str>, _>("due_at")?
            .map(instant)
            .transpose()?;
        items.push(json!({
            "id":id,"title":text(row,"title")?,"course_title":text(row,"course_title")?,
            "state":text(row,"state")?,"due_at":due,"time_zone":text(row,"time_zone")?
        }));
        if more && items.len() == cursor.limit as usize {
            next = json!({"at":instant(text(row,"created_at")?)?, "id":id});
        }
    }
    Ok(json!({"items":items,"next_cursor":next}))
}

// Preserve the historical order of attendance, grade and submission issues.
// Read each recorded mark once, without a participant x session SQL product.
async fn issues(db: &mut PgConnection, sessions: &[PgRow]) -> Result<Value> {
    let appointments = sessions
        .iter()
        .map(|s| -> Result<_> { Ok((text(s, "id")?, instant(text(s, "starts_at")?)?)) })
        .collect::<Result<Vec<_>>>()?;
    let marks = sqlx::query(
        "select user_id::text,session_id::text,register_status::text from private.progress_marks",
    )
    .fetch_all(&mut *db)
    .await?;
    let mut recorded = HashMap::<&str, HashSet<&str>>::new();
    for row in &marks {
        if matches!(
            row.try_get::<Option<&str>, _>("register_status")?,
            Some("present" | "absent" | "excused")
        ) {
            recorded
                .entry(text(row, "user_id")?)
                .or_default()
                .insert(text(row, "session_id")?);
        }
    }
    let mut items = vec![];
    let mut grades = vec![];
    let mut submissions = vec![];
    for r in sqlx::query(
        "select user_id::text,name,exam,scored,quiz,attempted,submissions,submitted
 from private.progress_closeout_people p order by p.name,p.user_id",
    )
    .fetch_all(db)
    .await?
    {
        let person_id = text(&r, "user_id")?;
        let person = text(&r, "name")?;
        let complete = recorded.get(person_id);
        for &(session_id, ref start) in &appointments {
            if !complete.is_some_and(|ids| ids.contains(session_id)) {
                items.push(
                    json!({"kind":"attendance","person_id":person_id,"person":person,
                    "session_id":session_id,"session_start":start}),
                );
            }
        }
        let flag = |name: &str| r.try_get::<bool, _>(name);
        let item = |kind: &str| {
            json!({"kind":kind,"person_id":person_id,"person":person,
            "session_id":null,"session_start":null})
        };
        if (flag("exam")? && !flag("scored")?) || (flag("quiz")? && !flag("attempted")?) {
            grades.push(item("grade"));
        }
        if flag("submissions")? && !flag("submitted")? {
            submissions.push(item("submission"));
        }
    }
    items.extend(grades);
    items.extend(submissions);
    Ok(Value::Array(items))
}

async fn plan(db: &mut PgConnection, ctx: &PgRow, reference: jiff::Timestamp) -> Result<Value> {
    use crate::invoice_repository::{canonical::canonical, period::stamp};
    let sessions = sqlx::query(
        "select s.id::text,s.starts_at::text,s.ends_at::text
         from private.progress_sessions s order by s.starts_at,s.id",
    )
    .fetch_all(&mut *db)
    .await?;
    let issues = issues(db, &sessions).await?;
    let mut can_close = ctx.try_get::<bool, _>("jobs")? && !sessions.is_empty();
    let mut entries = Vec::with_capacity(sessions.len());
    for slot in sessions {
        let start = stamp(text(&slot, "starts_at")?)?;
        let end = stamp(text(&slot, "ends_at")?)?;
        can_close &= end <= reference;
        entries.push(format!(
            r#"["{}", {}, {}]"#,
            text(&slot, "id")?,
            epoch(start),
            epoch(end)
        ));
    }
    let saved: Option<(String, String)> =
        sqlx::query_as("select review_token,reviewed_at::text from private.progress_saved")
            .fetch_optional(&mut *db)
            .await?;
    let (token, at) = if let Some((token, at)) = saved {
        (token, json!(instant(&at)?))
    } else {
        // The persisted token orders slots by UUID, not by start time.
        // Each entry starts with a fixed-width canonical UUID.
        entries.sort_unstable();
        let times = if entries.is_empty() {
            "null".into()
        } else {
            format!("[{}]", entries.join(", "))
        };
        let source = format!("[{times}, {}]", canonical(&issues));
        (fingerprint(&source), Value::Null)
    };
    let staff_rows =
        sqlx::query("select s.id::text,s.name from private.progress_staff s order by s.name,s.id")
            .fetch_all(&mut *db)
            .await?;
    let mut staff = Vec::with_capacity(staff_rows.len());
    for row in staff_rows {
        staff.push(json!({"id":text(&row,"id")?,"name":row.try_get::<Option<&str>,_>("name")?}));
    }
    let mut tasks = json!({});
    let rows = sqlx::query(
        "select kind,task_id::text,state::text,name from private.progress_visible_tasks",
    )
    .fetch_all(db)
    .await?;
    for row in rows {
        tasks[text(&row, "kind")?] = json!({"task_id":text(&row,"task_id")?,"state":text(&row,"state")?,"name":text(&row,"name")?});
    }
    Ok(
        json!({"can_close":can_close,"review_token":token,"items":issues,"staff":staff,"confirmed_at":at,"followups":tasks}),
    )
}

// Use the transaction's original instant for both the closeout cutoff and
// due dates, including when acquiring the write lock took time.
async fn reference(db: &mut PgConnection) -> Result<jiff::Timestamp> {
    let clock: String = sqlx::query_scalar("select transaction_timestamp()::text")
        .fetch_one(db)
        .await?;
    crate::invoice_repository::period::stamp(&clock)
}

pub(super) async fn read(db: &mut PgConnection, input: Key) -> Result<Value> {
    let ctx = context(db, &id(&input.p_course_run_id)?, None).await?;
    let at = reference(db).await?;
    plan(db, &ctx, at).await
}

fn assignees(input: &Value) -> Result<BTreeMap<String, String>> {
    input
        .as_object()
        .ok_or(BAD)?
        .iter()
        .map(|(key, value)| Ok((key.clone(), id(value.as_str().ok_or(BAD)?)?)))
        .collect()
}

fn label(kind: &str, de: bool) -> Result<String> {
    let part = match (kind, de) {
        ("attendance", true) => "Anwesenheit",
        ("grade", true) => "Bewertung",
        ("submission", true) => "Abgaben",
        ("attendance", false) => "Attendance",
        ("grade", false) => "Grades",
        ("submission", false) => "Submissions",
        _ => return Err(INVALID),
    };
    Ok(format!(
        "{}: {part}",
        if de {
            "Kursabschluss prüfen"
        } else {
            "Review course closeout"
        }
    ))
}

async fn task(
    db: &mut PgConnection,
    run: &str,
    ctx: &PgRow,
    kind: &str,
    target: &str,
    due: &str,
) -> Result<String> {
    let title = label(kind, text(ctx, "locale")?.starts_with("de"))?;
    let description = format!(
        "{}\n/courses/{run}/workspace#course-closeout",
        text(ctx, "title")?
    );
    if description.chars().count() > 8000 {
        return Err(BAD);
    }
    let zone = text(ctx, "time_zone")?;
    let payload = json!({"scope":"operations","state":"open","assignee_id":target,"title":title,"description":description,
 "due_at":due,"time_zone":zone,"source_message_id":null});
    let key: String = sqlx::query_scalar(
        crate::invoice_repository::business_activity::CREATED_PROGRESS_MAKE_TASK,
    )
    .bind(target)
    .bind(title)
    .bind(description)
    .bind(due)
    .bind(zone)
    .bind(payload.to_string())
    .fetch_one(&mut *db)
    .await?;
    sqlx::query("select set_config('luminovia.progress_task',$1,true)")
        .bind(&key)
        .execute(&mut *db)
        .await?;
    let row = sqlx::query(ONE_TASK)
        .bind(&key)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let after = task_json(row)?;
    let history = sqlx::query(
        "insert into private.progress_make_history(task_id,actor_id,before_state,after_state)
         values ($1::text::uuid,auth.uid(),null,$2::text::jsonb)",
    )
    .bind(&key)
    .bind(after.to_string())
    .execute(&mut *db)
    .await?;
    if history.rows_affected() != 1 {
        return Err(DENIED);
    }
    if target != text(ctx, "actor")? {
        crate::invoice_repository::notification_create::Notice::Closeout { user: target }
            .insert(db, &key)
            .await?;
    }
    Ok(key)
}

pub(super) async fn confirm(db: &mut PgConnection, input: Confirm) -> Result<Value> {
    let run = id(&input.p_course_run_id)?;
    let ctx = context(db, &run, None).await?;
    if !ctx.try_get::<bool, _>("jobs")? {
        return Err(DENIED);
    }
    lock(db, true, true).await?;
    let at = reference(db).await?;
    let saved: Option<(String, bool)> =
        sqlx::query_as("select review_token,reviewed_by=auth.uid() from private.progress_saved")
            .fetch_optional(&mut *db)
            .await?;
    if let Some((token, own)) = saved {
        if !own || input.p_review_token != token {
            return Err(STALE);
        }
        let requested = assignees(&input.p_assignees).map_err(|_| STALE)?;
        let rows: Vec<(String, Option<String>)> =
            sqlx::query_as("select kind,original from private.progress_original_tasks")
                .fetch_all(&mut *db)
                .await?;
        if rows.len() != requested.len()
            || rows
                .iter()
                .any(|(k, who)| who.is_none() || requested.get(k) != who.as_ref())
        {
            return Err(STALE);
        }
        return plan(db, &ctx, at).await;
    }
    let before = plan(db, &ctx, at).await?;
    if before["can_close"] != true {
        return Err(BAD);
    }
    if before["review_token"] != input.p_review_token {
        return Err(STALE);
    }
    let requested = assignees(&input.p_assignees)?;
    let kinds = before["items"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .map(|v| v["kind"].as_str().ok_or(INVALID))
        .collect::<Result<BTreeSet<_>>>()?;
    if kinds.len() != requested.len() || requested.keys().any(|k| !kinds.contains(k.as_str())) {
        return Err(BAD);
    }
    let mut tasks = json!({});
    if !requested.is_empty() {
        if !ctx.try_get::<bool, _>("staff")? {
            return Err(DENIED);
        }
        let staff = before["staff"].as_array().ok_or(INVALID)?;
        if requested
            .values()
            .any(|who| !staff.iter().any(|s| s["id"] == who.as_str()))
        {
            return Err(DENIED);
        }
        sqlx::query("select pg_advisory_xact_lock(hashtextextended('task:'||auth.uid()::text,0))")
            .execute(&mut *db)
            .await?;
        let remaining = 5000_usize
            .checked_sub(requested.len())
            .ok_or(ReadError::TooLarge)?;
        let existing = sqlx::query("select 1 from private.progress_own_tasks limit $1")
            .bind(remaining as i64 + 1)
            .fetch_all(&mut *db)
            .await?;
        if existing.len() > remaining {
            return Err(ReadError::TooLarge);
        }
        let zone = text(&ctx, "time_zone")?;
        jiff::tz::TimeZone::get(zone).map_err(|_| BAD)?;
        let due = at
            .checked_add(jiff::SignedDuration::from_secs(7 * 86400))
            .map_err(|_| BAD)?;
        let due = crate::invoice_repository::period::utc(due);
        if !("2000".."2101").contains(&due.as_str()) {
            return Err(BAD);
        }
        for (kind, who) in requested {
            tasks[kind.as_str()] = json!(task(db, &run, &ctx, &kind, &who, &due).await?);
        }
    }
    sqlx::query(crate::activity_facts_sql::REVIEW)
        .bind(run)
        .bind(input.p_review_token)
        .bind(before["items"].to_string())
        .bind(tasks.to_string())
        .execute(&mut *db)
        .await?;
    plan(db, &ctx, at).await
}
