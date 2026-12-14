use super::*;
use crate::invoice_repository::learning_notices::Notice;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    p_run_id: String,
    #[serde(default)]
    p_search: String,
    #[serde(default)]
    p_include_archived: bool,
    #[serde(default)]
    p_offset: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    p_run_id: String,
    p_action: String,
    p_payload: Value,
    p_expected_version: i32,
}
pub(super) async fn search(db: &mut PgConnection, p: Search) -> Result<Value> {
    let a = access(db, &p.p_run_id).await?;
    if !a.staff {
        return Err(DENIED);
    }
    let needle = p.p_search.trim_matches(' ').to_lowercase();
    check(needle.chars().count() <= 120 && !needle.contains('\0') && p.p_offset >= 0)?;
    let rows=sqlx::query("select id::text,revision,content::text,topic,difficulty,archived,attribution::text,own
 from private.assessment_bank where ($1 or not archived) and (strpos(lower(topic),$2)>0 or strpos(lower(content->>'prompt'),$2)>0)
 order by id limit 21 offset $3").bind(p.p_include_archived).bind(needle).bind(p.p_offset).fetch_all(db).await?;
    let mut items = Vec::with_capacity(rows.len().min(20));
    for r in rows.iter().take(20) {
        let mine = r.try_get::<Option<bool>, _>("own")?.unwrap_or_default();
        items.push(json!({"id":r.try_get::<&str,_>("id")?,"revision":r.try_get::<i32,_>("revision")?,
 "content":decode(r.try_get("content")?)?,"topic":r.try_get::<&str,_>("topic")?,"difficulty":r.try_get::<&str,_>("difficulty")?,
 "archived":r.try_get::<bool,_>("archived")?,"h5p_attribution":r.try_get::<Option<&str>,_>("attribution")?.map(decode).transpose()?,
 "can_edit":a.writable&&(a.manager||mine)}));
    }
    Ok(json!({"items":items,"has_more":rows.len()>20}))
}
pub(in crate::invoice_repository) fn item(v: &Value) -> Result<Value> {
    keys(v, &["prompt", "options", "correct"])?;
    let prompt = trim(text(v, "prompt")?, 500)?;
    let raw = v["options"].as_array().ok_or(BAD)?;
    check((2..=6).contains(&raw.len()))?;
    let options = raw
        .iter()
        .map(|x| trim(x.as_str().ok_or(BAD)?, 300))
        .collect::<Result<Vec<_>>>()?;
    let correct = number(&v["correct"], 0, options.len() as i32 - 1)?;
    Ok(json!({"prompt":prompt,"options":options,"correct":correct}))
}
fn lower_id(v: &Value, key: &str) -> Result<String> {
    let raw = text(v, key)?;
    let normalized = id(raw)?;
    check(normalized == raw)?;
    Ok(normalized)
}
pub(super) async fn apply(db: &mut PgConnection, p: Change) -> Result<Value> {
    let v = &p.p_payload;
    let expected = p.p_expected_version;
    check(expected >= 0 && v.is_object())?;
    let a = lock(db, &p.p_run_id, true).await?;
    if p.p_action == "configure" {
        return configure(db, &a.run, v, expected).await;
    }
    check(matches!(p.p_action.as_str(), "save" | "set_archived"))?;
    let key = lower_id(v, "id")?;
    if p.p_action == "save" && expected == 0 {
        sqlx::query("insert into private.assess_bank_head(id,organisation_id,author_id,revision)
 select $1::text::uuid,organisation_id,auth.uid(),1 from private.assessment_course on conflict do nothing")
 .bind(&key).execute(&mut *db).await?;
    }
    sqlx::query("select id from private.assess_bank_head where id=$1::text::uuid for update")
        .bind(&key)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let current:Option<(i32,String,String,String,bool)>=sqlx::query_as("select revision,content::text,topic,difficulty,archived from private.assessment_bank where id=$1::text::uuid")
 .bind(&key).fetch_optional(&mut *db).await?;
    let (revision, old, topic, difficulty, archived) = current.unwrap_or_default();
    let (body, next_topic, level, hidden) = if p.p_action == "save" {
        keys(v, &["id", "content", "topic", "difficulty"])?;
        if archived {
            return Err(CONFLICT);
        }
        let level = text(v, "difficulty")?;
        check(matches!(
            level,
            "introductory" | "intermediate" | "advanced"
        ))?;
        (
            item(&v["content"])?,
            trim(text(v, "topic")?, 120)?,
            level,
            false,
        )
    } else {
        keys(v, &["id", "archived"])?;
        (
            decode(&old)?,
            topic.as_str(),
            difficulty.as_str(),
            v["archived"].as_bool().ok_or(BAD)?,
        )
    };
    if revision > 0
        && (revision - 1..=revision).contains(&expected)
        && decode(&old)? == body
        && next_topic == topic
        && level == difficulty
        && archived == hidden
    {
        return Ok(json!({"id":key,"version":revision}));
    }
    if expected != revision {
        return Err(CONFLICT);
    }
    let next = revision.checked_add(1).ok_or(BAD)?;
    sqlx::query("insert into private.assess_bank_items(question_id,revision,content,topic,difficulty,archived,created_by)
 values($1::text::uuid,$2,$3::text::jsonb,$4,$5,$6,auth.uid())")
 .bind(&key).bind(next).bind(body.to_string()).bind(next_topic).bind(level).bind(hidden).execute(&mut *db).await?;
    sqlx::query("update private.assess_bank_head set revision=$2 where id=$1::text::uuid")
        .bind(&key)
        .bind(next)
        .execute(&mut *db)
        .await?;
    audit(
        db,
        &key,
        &format!("course.question_bank.{}", p.p_action),
        json!({"run_id":a.run,"revision":next,"archived":hidden}),
    )
    .await?;
    Ok(json!({"id":key,"version":next}))
}

async fn configure(db: &mut PgConnection, run: &str, v: &Value, expected: i32) -> Result<Value> {
    keys(
        v,
        &[
            "entries",
            "published",
            "pass_percent",
            "max_attempts",
            "shuffle",
            "draw_count",
        ],
    )?;
    let mut entries = v["entries"].as_array().ok_or(BAD)?.clone();
    check((1..=20).contains(&entries.len()))?;
    let published = v["published"].as_bool().ok_or(BAD)?;
    let shuffle = v["shuffle"].as_bool().ok_or(BAD)?;
    let threshold = number(&v["pass_percent"], 50, 100)?;
    let attempts = number(&v["max_attempts"], 1, 10)?;
    let draw = v
        .get("draw_count")
        .map(|n| number(n, 1, entries.len() as i32 - 1))
        .transpose()?;
    if draw.is_some() {
        check(!shuffle && entries.iter().all(|e| e.get("question_id").is_some()))?;
    }
    if shuffle {
        quiz::shuffle(&mut entries)?;
    }
    let mut questions = Vec::with_capacity(entries.len());
    // Bind the same validated tuples for the read and the versioned write.
    // Keep quiz position independent of the deterministic lock order.
    let mut positions = Vec::<i32>::new();
    let mut keys_by_position = Vec::<String>::new();
    let mut revisions = Vec::<i32>::new();
    let mut ids = BTreeSet::new();
    for (position, entry) in entries.iter().enumerate() {
        if entry.get("question_id").is_none() {
            questions.push(item(entry)?);
            continue;
        }
        keys(entry, &["question_id", "revision"])?;
        let key = lower_id(entry, "question_id")?;
        check(ids.insert(key.clone()))?;
        let revision = number(&entry["revision"], 1, 999999999)?;
        positions.push(position as i32);
        keys_by_position.push(key);
        revisions.push(revision);
        questions.push(Value::Null);
    }
    if !positions.is_empty() {
        let selected: Vec<String> = ids.into_iter().collect();
        sqlx::query("select id from private.assess_bank_source where id=any($1::text[]::uuid[]) order by id for share").bind(selected).execute(&mut *db).await?;
        let sources:Vec<(i32,String)>=sqlx::query_as(
            "select x.position,s.content::text
             from unnest($1::int[],$2::text[]::uuid[],$3::int[]) x(position,question_id,question_revision)
             join private.assessment_sources s on s.question_id=x.question_id and s.revision=x.question_revision"
        ).bind(&positions).bind(&keys_by_position).bind(&revisions).fetch_all(&mut *db).await?;
        if sources.len() != positions.len() {
            return Err(CONFLICT);
        }
        for (position, body) in sources {
            questions[position as usize] = decode(&body)?;
        }
    }
    sqlx::query("insert into private.assess_bank_quiz(run_id) values($1::text::uuid) on conflict do nothing")
 .bind(run).execute(&mut *db).await?;
    let next = expected.checked_add(1).ok_or(BAD)?;
    sqlx::query(
        "update private.assess_bank_quiz set version=$1 where version=$2 returning version",
    )
    .bind(next)
    .bind(expected)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(CONFLICT)?;
    let notice = published.then_some(Notice::Quiz(next));
    if let Some(notice) = notice {
        notice.arm(db, run).await?;
    }
    arm_quiz_draft_cleanup(db, run, next, None).await?;
    sqlx::query("insert into private.assess_bank_versions(run_id,version,questions,pass_percent,max_attempts,published)
 values($1::text::uuid,$2,$3::text::jsonb,$4,$5,$6)").bind(run).bind(next).bind(Value::Array(questions).to_string())
 .bind(threshold).bind(attempts).bind(published).execute(&mut *db).await?;
    clear_superseded_quiz_drafts(db).await?;
    if let Some(notice) = notice {
        notice.emit(db, run).await?;
    }
    if !positions.is_empty() {
        let written=sqlx::query(
            "insert into private.assess_bank_links(run_id,quiz_version,position,question_id,question_revision)
             select $1::text::uuid,$2,x.position,x.question_id,x.question_revision
             from unnest($3::int[],$4::text[]::uuid[],$5::int[]) x(position,question_id,question_revision)"
        ).bind(run).bind(next).bind(&positions).bind(keys_by_position).bind(revisions)
            .execute(&mut *db).await?.rows_affected();
        if written != positions.len() as u64 {
            return Err(CONFLICT);
        }
    }
    if let Some(draw) = draw {
        sqlx::query("insert into private.assess_bank_pool(run_id,quiz_version,draw_count) values($1::text::uuid,$2,$3)")
 .bind(run).bind(next).bind(draw).execute(db).await?;
    }
    Ok(json!({"version":next}))
}
