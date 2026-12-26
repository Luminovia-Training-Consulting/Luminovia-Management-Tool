use super::*;
use crate::invoice_repository::learning_notices::Notice;
mod dao;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseQuestionBankInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    p_run_id: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    p_include_archived: bool,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i32>", optional))]
    p_offset: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseQuestionBankActionInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Change {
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
    let rows = dao::search(db, p.p_include_archived, &needle, p.p_offset).await?;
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
        dao::ensure(db, &key).await?;
    }
    crate::invoice_repository::row_dao::assess_bank_head(&key)
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let current = dao::current(db, &key).await?;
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
    if !dao::save(db, &key, next, body.to_string(), next_topic, level, hidden).await? {
        return Err(CONFLICT);
    }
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
    let mut links = Vec::new();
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
        links.push(dao::Link {
            position,
            key,
            revision,
        });
        questions.push(Value::Null);
    }
    if !links.is_empty() {
        let mut sources = std::collections::BTreeMap::new();
        for (key, revision, body) in dao::sources(db, &links).await? {
            if sources.insert((key, revision), body).is_some() {
                return Err(CONFLICT);
            }
        }
        for link in &links {
            let body = sources
                .remove(&(link.key.clone(), link.revision))
                .ok_or(CONFLICT)?;
            questions[link.position] = decode(&body)?;
        }
    }
    let next = expected.checked_add(1).ok_or(BAD)?;
    if !dao::advance(db, run, expected, next).await? {
        return Err(CONFLICT);
    }

    let notice = published.then_some(Notice::BankQuiz(next));
    if let Some(notice) = notice {
        notice.arm(db, run).await?;
    }
    arm_quiz_draft_cleanup(db, run, next, None).await?;
    dao::version(
        db,
        run,
        next,
        Value::Array(questions).to_string(),
        threshold,
        attempts,
        published,
    )
    .await?;
    clear_superseded_quiz_drafts(db).await?;
    if let Some(notice) = notice {
        notice.emit(db, run).await?;
    }
    if !links.is_empty() && !dao::link(db, run, next, &links).await? {
        return Err(CONFLICT);
    }
    if let Some(draw) = draw {
        dao::pool(db, run, next, draw).await?;
    }
    Ok(json!({"version":next}))
}
