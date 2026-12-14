use super::*;
use std::collections::{BTreeMap, BTreeSet};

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
    let rows: Vec<String> = sqlx::query_scalar(
        "select row_to_json(f)::text from private.progress_followups f
 where ($1::text is null or (f.created_at,f.id)<($1::text::timestamptz,$2::text::uuid))
 order by f.created_at desc,f.id desc limit $3",
    )
    .bind(cursor.at)
    .bind(cursor.key)
    .bind(cursor.limit + 1)
    .fetch_all(db)
    .await?;
    let more = rows.len() > cursor.limit as usize;
    let mut items = vec![];
    let mut next = Value::Null;
    for row in rows.into_iter().take(cursor.limit as usize) {
        let mut item = parse(&row)?;
        let at = item
            .as_object_mut()
            .ok_or(INVALID)?
            .remove("created_at")
            .ok_or(INVALID)?;
        if more {
            next = json!({"at":at,"id":item["id"]})
        }
        items.push(item);
    }
    Ok(json!({"items":items,"next_cursor":next}))
}

async fn issues(db: &mut PgConnection) -> Result<Value> {
    let mut items = vec![];
    let missing=sqlx::query("select p.user_id::text,p.name,s.id::text,to_json(s.starts_at)::text as starts
 from private.progress_members p cross join private.progress_sessions s
 where not exists(select from private.progress_marks a where a.user_id=p.user_id and a.session_id=s.id
 and a.register_status in ('present','absent','excused')) order by p.name,p.user_id,s.starts_at,s.id")
 .fetch_all(&mut *db).await?;
    for r in missing {
        items.push(
            json!({"kind":"attendance","person_id":text(&r,"user_id")?,"person":text(&r,"name")?,
 "session_id":text(&r,"id")?,"session_start":parse(text(&r,"starts")?)?}),
        );
    }
    let mut submissions = vec![];
    for r in sqlx::query(
        "select user_id::text,name,exam,scored,quiz,attempted,submissions,submitted
 from private.progress_closeout_people p order by p.name,p.user_id",
    )
    .fetch_all(db)
    .await?
    {
        let flag = |name: &str| r.try_get::<bool, _>(name);
        let item = |kind: &str| -> Result<Value> {
            Ok(
                json!({"kind":kind,"person_id":text(&r,"user_id")?,"person":text(&r,"name")?,
 "session_id":null,"session_start":null}),
            )
        };
        if (flag("exam")? && !flag("scored")?) || (flag("quiz")? && !flag("attempted")?) {
            items.push(item("grade")?);
        }
        if flag("submissions")? && !flag("submitted")? {
            submissions.push(item("submission")?);
        }
    }
    items.extend(submissions);
    Ok(Value::Array(items))
}

async fn plan(db: &mut PgConnection, ctx: &PgRow) -> Result<Value> {
    let issues = issues(db).await?;
    let sessions=sqlx::query("select s.id::text,extract(epoch from starts_at)::text as start_epoch,
 extract(epoch from ends_at)::text as end_epoch,ends_at<=now() as ended from private.progress_sessions s order by s.id")
 .fetch_all(&mut *db).await?;
    let mut can_close = ctx.try_get::<bool, _>("jobs")? && !sessions.is_empty();
    let mut entries = vec![];
    for slot in sessions {
        can_close &= slot.try_get::<bool, _>("ended")?;
        // Leave the epoch numerals intact: PostgreSQL includes six fractional
        // digits in this legacy digest, even for integral seconds.
        entries.push(format!(
            r#"["{}",{},{}]"#,
            text(&slot, "id")?,
            text(&slot, "start_epoch")?,
            text(&slot, "end_epoch")?
        ));
    }
    let saved: Option<(String, String)> = sqlx::query_as(
        "select review_token,to_json(reviewed_at)::text from private.progress_saved",
    )
    .fetch_optional(&mut *db)
    .await?;
    let (token, at) = if let Some((token, at)) = saved {
        (token, parse(&at)?)
    } else {
        let times = if entries.is_empty() {
            "null".into()
        } else {
            format!("[{}]", entries.join(","))
        };
        let canonical: String = sqlx::query_scalar("select $1::text::jsonb::text")
            .bind(format!("[{times},{issues}]"))
            .fetch_one(&mut *db)
            .await?;
        (fingerprint(&canonical), Value::Null)
    };
    let staff = array(
        sqlx::query_scalar(
            "select row_to_json(s)::text from private.progress_staff s order by s.name,s.id",
        )
        .fetch_all(&mut *db)
        .await?,
    )?;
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

pub(super) async fn read(db: &mut PgConnection, input: Key) -> Result<Value> {
    let ctx = context(db, &id(&input.p_course_run_id)?, None).await?;
    plan(db, &ctx).await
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
    let due:String=sqlx::query_scalar("select to_json(now()+interval '7 days')::text from pg_catalog.pg_timezone_names where name=$1").bind(zone).fetch_optional(&mut *db).await?.ok_or(BAD)?;
    let due = parse(&due)?;
    let due = due.as_str().ok_or(INVALID)?;
    if !("2000".."2101").contains(&due) {
        return Err(BAD);
    }
    let payload = json!({"scope":"operations","state":"open","assignee_id":target,"title":title,"description":description,
 "due_at":due,"time_zone":zone,"source_message_id":null});
    let key:String=sqlx::query_scalar("insert into private.progress_make_task(creator_id,assignee_id,scope,title,description,state,due_at,time_zone,source_message_id,client_id,request_payload)
 values(auth.uid(),$1::text::uuid,'operations',$2,$3,'open',$4::text::timestamptz,$5,null,gen_random_uuid(),$6::text::jsonb)
 returning id::text")
 .bind(target).bind(title).bind(description).bind(due).bind(zone).bind(payload.to_string()).fetch_one(&mut *db).await?;
    sqlx::query("select set_config('luminovia.progress_task',$1,true)")
        .bind(&key)
        .execute(&mut *db)
        .await?;
    let history=sqlx::query("insert into private.progress_make_history(task_id,actor_id,before_state,after_state)
 select t.id,auth.uid(),null,to_jsonb(t) from (select id,title,description,scope,state,due_at,time_zone,version,
 creator_id,assignee_id,display_name assignee_name,source_message_id,room_id source_room_id,created_at,updated_at
 from private.work_visible where id=$1::text::uuid) t")
 .bind(&key).execute(&mut *db).await?;
    if history.rows_affected() != 1 {
        return Err(DENIED);
    }
    if target != text(ctx, "actor")? {
        sqlx::query(
            "insert into private.progress_make_notice(user_id,kind,resource_id)
 values($1::text::uuid,'task_assigned',$2::text::uuid)
 on conflict(user_id,kind,resource_id) do update set created_at=now(),read_at=null",
        )
        .bind(target)
        .bind(&key)
        .execute(db)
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
        return plan(db, &ctx).await;
    }
    let before = plan(db, &ctx).await?;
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
        for (kind, who) in requested {
            tasks[kind.as_str()] = json!(task(db, &run, &ctx, &kind, &who).await?);
        }
    }
    sqlx::query("insert into private.progress_make_review(course_run_id,reviewed_by,review_token,exceptions,followups)
 values($1::text::uuid,auth.uid(),$2,$3::text::jsonb,$4::text::jsonb)")
 .bind(run).bind(input.p_review_token).bind(before["items"].to_string()).bind(tasks.to_string()).execute(&mut *db).await?;
    plan(db, &ctx).await
}
