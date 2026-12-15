use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct List {
    p_scope: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "default_limit")]
    p_limit: i64,
    p_course_run_id: Option<String>,
}
fn default_limit() -> i64 {
    25
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Detail {
    p_session_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sign {
    p_session_id: String,
    p_expected_revision: i32,
    p_expected_start: String,
    p_expected_end: String,
    p_topic: String,
    p_description: String,
    p_request_id: String,
}

async fn scope(db: &mut PgConnection, value: &str) -> Result<()> {
    if !matches!(value, "own" | "management" | "customer" | "detail") {
        return Err(BAD);
    }
    sqlx::query("select set_config('luminovia.att_lesson_scope',$1,true)")
        .bind(value)
        .execute(&mut *db)
        .await?;
    sqlx::query("select id from private.att_lesson_actor")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
async fn load(
    db: &mut PgConnection,
    cursor: &Cursor,
    run: Option<String>,
    key: Option<String>,
) -> Result<Vec<Value>> {
    let detail = key.is_some();
    // PostgreSQL persists microseconds. Use one cutoff for pagination and
    // the detail decision, even if a session ends while fetching history.
    let now =
        Timestamp::from_microsecond(Timestamp::now().as_microsecond()).map_err(|_| INVALID)?;
    let slots=sqlx::query("select s.id::text,s.course_run_id::text,s.title,s.lecturer_name,
 s.starts_at::text,s.ends_at::text,s.time_zone,s.signable
 from private.att_lesson_scope_rows s where ($1::text is null or (s.starts_at,s.id)<($1::text::timestamptz,$2::text::uuid))
 and ($3::text is null or s.course_run_id=$3::text::uuid) and ($4::text is null or s.id=$4::text::uuid)
 and ($4::text is not null or s.ends_at<=$6::text::timestamptz)
 and (s.signable or exists(select from private.att_lesson_versions v where v.session_id=s.id))
 order by s.starts_at desc,s.id desc limit $5")
 .bind(&cursor.at).bind(&cursor.key).bind(run).bind(key).bind(cursor.limit+1).bind(utc(now)).fetch_all(&mut *db).await?;
    let keys = slots
        .iter()
        .map(|r| text(r, "id").map(str::to_owned))
        .collect::<Result<Vec<_>>>()?;
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let heads = latest(db, &keys).await?;
    let versions=sqlx::query("select k.id::text,item.revision,item.lecturer_name,item.scheduled_start::text,item.scheduled_end::text,item.time_zone,item.topic,item.description,item.signed_at::text from unnest($1::text[]::uuid[]) k(id)
 cross join lateral (select revision,lecturer_name,scheduled_start,scheduled_end,time_zone,topic,description,signed_at
 from private.att_lesson_versions v where v.session_id=k.id order by v.revision desc limit $2) item
 order by k.id,item.revision desc").bind(&keys).bind(if detail{25_i64}else{1}).fetch_all(db).await?;
    let mut grouped = std::collections::BTreeMap::<String, Vec<Value>>::new();
    for r in versions {
        grouped
            .entry(text(&r, "id")?.into())
            .or_default()
            .push(receipt(&r)?);
    }
    let mut items = vec![];
    for s in slots {
        let key = text(&s, "id")?;
        let mut versions = grouped.remove(key).unwrap_or_default().into_iter();
        let signed = versions.next();
        let end = stamp(text(&s, "ends_at")?)?;
        let sign = end <= now && s.try_get::<bool, _>("signable")?;
        if !sign && signed.is_none() {
            if detail && end > now {
                return Err(DENIED);
            }
            return Err(INVALID);
        }
        items.push(json!({"session_id":key,"course_run_id":text(&s,"course_run_id")?,"title":text(&s,"title")?,
 "lecturer_name":text(&s,"lecturer_name")?,"scheduled_start":utc(stamp(text(&s,"starts_at")?)?),
 "scheduled_end":utc(end),"time_zone":text(&s,"time_zone")?,
 "can_sign":sign,"expected_revision":sign.then_some(heads.get(key).copied().unwrap_or_default()),
 "signed":signed,"history":versions.collect::<Vec<_>>()}));
    }
    Ok(items)
}
pub(super) async fn list(db: &mut PgConnection, input: List) -> Result<Value> {
    let cursor = Cursor::new(input.p_before_at, input.p_before_id, input.p_limit, 50)?;
    let run = input.p_course_run_id.as_deref().map(id).transpose()?;
    if input.p_scope == "detail" {
        return Err(BAD);
    }
    scope(db, &input.p_scope).await?;
    let mut items = load(db, &cursor, run, None).await?;
    let more = items.len() > input.p_limit as usize;
    items.truncate(input.p_limit as usize);
    Ok(json!({"items":items,"has_more":more}))
}
pub(super) async fn detail(db: &mut PgConnection, input: Detail) -> Result<Value> {
    let key = id(&input.p_session_id)?;
    scope(db, "detail").await?;
    let cursor = Cursor::new(None, None, 1, 1)?;
    load(db, &cursor, None, Some(key))
        .await?
        .pop()
        .ok_or(DENIED)
}
pub(super) async fn sign(db: &mut PgConnection, input: Sign) -> Result<Value> {
    lms(db).await?;
    let key = id(&input.p_session_id)?;
    let req = id(&input.p_request_id)?;
    let topic = bounded(&input.p_topic, 1, 200)?;
    let description = bounded(&input.p_description, 1, 4000)?;
    let start = time(&input.p_expected_start)?;
    let end = time(&input.p_expected_end)?;
    let expected = input.p_expected_revision;
    if expected < 0 {
        return Err(BAD);
    }
    context(db, "", &key).await?;
    let (actor, name) = profile(db).await?;
    advisory(db, &actor).await?;
    advisory(db, &format!("course-lesson-log:{actor}:{req}")).await?;
    sqlx::query("select id from private.att_sign_claim for update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select id from private.att_sign_session for update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let current = sqlx::query(
        "select course_run_id::text,organisation_id::text,starts_at::text,ends_at::text,
 time_zone,blocked from private.att_sign_scope",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let run = text(&current, "course_run_id")?;
    let org = current.try_get::<Option<&str>, _>("organisation_id")?;
    let rev = expected.checked_add(1).ok_or(STALE)?;
    let existing = sqlx::query(
        "select session_id::text,course_run_id::text,organisation_id::text,revision,
 scheduled_start::text,scheduled_end::text,topic,description,lecturer_name,time_zone,signed_at::text
 from private.att_sign_versions v where request_id=$1::text::uuid",
    )
    .bind(&req)
    .fetch_optional(&mut *db)
    .await?;
    if let Some(row) = existing {
        if text(&row, "session_id")? != key
            || text(&row, "course_run_id")? != run
            || row.try_get::<Option<&str>, _>("organisation_id")? != org
            || row.try_get::<i32, _>("revision")? != rev
            || stamp(text(&row, "scheduled_start")?)? != start
            || stamp(text(&row, "scheduled_end")?)? != end
            || text(&row, "topic")? != topic
            || text(&row, "description")? != description
        {
            return Err(BAD);
        }
        return receipt(&row);
    }
    if current.try_get::<bool, _>("blocked")? {
        return Err(DENIED);
    }
    if latest(db, std::slice::from_ref(&key))
        .await?
        .get(&key)
        .copied()
        .unwrap_or_default()
        != expected
        || stamp(text(&current, "starts_at")?)? != start
        || stamp(text(&current, "ends_at")?)? != end
    {
        return Err(STALE);
    }
    if end > jiff::Timestamp::now() {
        return Err(BAD);
    }
    let signed=sqlx::query("insert into private.att_sign_entry
 (session_id,revision,course_run_id,organisation_id,lecturer_id,lecturer_name,scheduled_start,scheduled_end,time_zone,topic,description,request_id)
 values($1::text::uuid,$2,$3::text::uuid,$4::text::uuid,auth.uid(),$5,$6::text::timestamptz,$7::text::timestamptz,$8,$9,$10,$11::text::uuid)
 returning revision,lecturer_name,scheduled_start::text,scheduled_end::text,time_zone,topic,description,signed_at::text")
 .bind(&key).bind(rev).bind(run).bind(org).bind(name).bind(utc(start)).bind(utc(end)).bind(text(&current,"time_zone")?)
 .bind(topic).bind(description).bind(req).fetch_one(&mut *db).await?;
    audit(
        db,
        "course_lesson_log.signed",
        &key,
        json!({"course_run_id":run,"revision":rev}),
    )
    .await?;
    receipt(&signed)
}
fn receipt(row: &PgRow) -> Result<Value> {
    use super::super::records::instant;
    Ok(
        json!({"revision":row.try_get::<i32,_>("revision")?,"lecturer_name":text(row,"lecturer_name")?,
    "scheduled_start":instant(text(row,"scheduled_start")?)?,"scheduled_end":instant(text(row,"scheduled_end")?)?,
    "time_zone":text(row,"time_zone")?,"topic":text(row,"topic")?,"description":text(row,"description")?,
    "signed_at":instant(text(row,"signed_at")?)?}),
    )
}

// The signing revision covers all receipts on the session. The actor's
// visible history can be narrower after a lecturer reassignment.
async fn latest(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<std::collections::BTreeMap<String, i32>> {
    let mut rows=sqlx::query_as::<_,(String,i32)>("select session_id::text,revision from private.att_revision_numbers where session_id=any($1::text[]::uuid[])").bind(ids).fetch(db);
    let mut heads = std::collections::BTreeMap::new();
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (id, number) = row?;
        let current = heads.entry(id).or_insert(0);
        *current = (*current).max(number);
    }
    Ok(heads)
}
