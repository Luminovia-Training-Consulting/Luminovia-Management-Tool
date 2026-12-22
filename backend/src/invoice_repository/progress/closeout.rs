use super::*;
use crate::invoice_repository::{
    records::instant,
    training::receipts::epoch,
    work::{task as visible_task, task_json},
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
#[path = "closeout/dao.rs"]
mod dao;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseCloseoutKeyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Key {
    p_course_run_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ConfirmCourseCloseoutInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Confirm {
    p_course_run_id: String,
    p_review_token: String,
    p_assignees: Value,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseCloseoutFollowupsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "limit")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i64>", optional))]
    p_limit: i64,
}
fn limit() -> i64 {
    30
}
pub(super) async fn followups(db: &mut PgConnection, input: Page) -> Result<Value> {
    if !dao::internal_actor(db).await? {
        return Err(DENIED);
    }
    let cursor = Cursor::new(input.p_before_at, input.p_before_id, input.p_limit, 100)?;
    let rows = dao::followups(
        db,
        cursor.at.as_deref(),
        cursor.key.as_deref(),
        cursor.limit + 1,
    )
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
    let marks = dao::marks(db).await?;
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
    // One scoped statement snapshot. Evidence precedes the ordered roster,
    // so only one set of flags per learner is retained.
    #[derive(Default)]
    struct Evidence {
        scored: bool,
        attempted: bool,
        submitted: bool,
    }
    let mut evidence = HashMap::<String, Evidence>::new();
    let mut exam = false;
    let mut quiz = false;
    let mut has_submissions = false;
    let mut items = vec![];
    let mut grades = vec![];
    let mut submissions = vec![];
    let mut rows = dao::closeout_facts(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let r = row?;
        let kind = text(&r, "kind")?;
        match kind {
            "exam" => exam = true,
            "quiz" => quiz = true,
            "submissions" => has_submissions = true,
            "scored" | "attempted" | "submitted" => {
                let entry = evidence.entry(text(&r, "user_id")?.to_owned()).or_default();
                match kind {
                    "scored" => entry.scored = true,
                    "attempted" => entry.attempted = true,
                    _ => entry.submitted = true,
                }
            }
            "person" => (),
            _ => return Err(INVALID),
        }
        if kind != "person" {
            continue;
        }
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
        let item = |kind: &str| {
            json!({"kind":kind,"person_id":person_id,"person":person,
            "session_id":null,"session_start":null})
        };
        let flags = evidence.remove(person_id).unwrap_or_default();
        if (exam && !flags.scored) || (quiz && !flags.attempted) {
            grades.push(item("grade"));
        }
        if has_submissions && !flags.submitted {
            submissions.push(item("submission"));
        }
    }
    items.extend(grades);
    items.extend(submissions);
    Ok(Value::Array(items))
}

async fn plan(db: &mut PgConnection, ctx: &PgRow, reference: jiff::Timestamp) -> Result<Value> {
    use crate::invoice_repository::{canonical::canonical, period::stamp};
    let sessions = dao::sessions(db).await?;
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
    let saved = dao::saved(db).await?;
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
    let staff = dao::staff(db)
        .await?
        .into_iter()
        .map(|(id, name)| json!({"id":id,"name":name}))
        .collect::<Vec<_>>();
    let mut tasks = json!({});
    let rows = dao::visible_tasks(db).await?;
    for row in rows {
        tasks[text(&row, "kind")?] = json!({"task_id":text(&row,"task_id")?,"state":text(&row,"state")?,"name":text(&row,"name")?});
    }
    Ok(
        json!({"can_close":can_close,"review_token":token,"items":issues,"staff":staff,"confirmed_at":at,"followups":tasks}),
    )
}

pub(super) async fn read(db: &mut PgConnection, input: Key) -> Result<Value> {
    // Anchor the entire operation before acquiring locks, including follow-up due dates.
    let at = jiff::Timestamp::now();
    let ctx = context(db, &id(&input.p_course_run_id)?, None).await?;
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
    use crate::invoice_repository::workflow_activity_dao::{Followup, create};
    let key = create(
        db,
        Followup {
            target,
            title,
            description,
            due,
            zone,
            payload: payload.to_string(),
        },
    )
    .await?;
    local_context!(&mut *db, "progress_task" => &key).await?;
    let row = visible_task(db, &key).await?.ok_or(DENIED)?;
    let after = task_json(row)?;
    if !dao::history(db, &key, after.to_string()).await? {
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
    // Anchor the entire operation before acquiring locks, including follow-up due dates.
    let at = jiff::Timestamp::now();
    let ctx = context(db, &run, None).await?;
    if !ctx.try_get::<bool, _>("jobs")? {
        return Err(DENIED);
    }
    lock(db, true, true).await?;
    let saved = dao::saved_owner(db).await?;
    if let Some((token, own)) = saved {
        if !own || input.p_review_token != token {
            return Err(STALE);
        }
        let requested = assignees(&input.p_assignees).map_err(|_| STALE)?;
        let rows = dao::original_tasks(db).await?;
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
        crate::invoice_repository::context_dao::Lock::actor("task:", "")
            .acquire(&mut *db)
            .await?;
        let remaining = 5000_usize
            .checked_sub(requested.len())
            .ok_or(ReadError::TooLarge)?;
        if dao::at_task_quota(db, remaining).await? {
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
    crate::invoice_repository::workflow_activity_dao::review(
        db,
        &run,
        input.p_review_token,
        before["items"].to_string(),
        tasks.to_string(),
    )
    .await?;
    plan(db, &ctx, at).await
}
