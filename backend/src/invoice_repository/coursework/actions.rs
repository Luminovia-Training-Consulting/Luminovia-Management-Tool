use super::*;
use crate::invoice_repository::learning_notices::Notice;
#[path = "actions/dao.rs"]
mod dao;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Input {
    p_run_id: String,
    p_assignment_id: String,
    p_action: String,
    p_payload: Value,
    p_expected_version: i32,
}
fn size(v: &Value) -> usize {
    match v {
        Value::Array(a) => 2 + a.len().saturating_sub(1) * 2 + a.iter().map(size).sum::<usize>(),
        Value::Object(o) => {
            2 + o.len().saturating_sub(1) * 2
                + o.iter()
                    .map(|(k, x)| json!(k).to_string().len() + 2 + size(x))
                    .sum::<usize>()
        }
        _ => v.to_string().len(),
    }
}
pub(super) fn deadline(v: &Value) -> Result<Timestamp> {
    let s = v.as_str().ok_or(BAD)?;
    let base = s
        .strip_suffix('Z')
        .or_else(|| {
            s.len().checked_sub(6).and_then(|i| {
                s.get(..i).filter(|_| {
                    matches!(s.as_bytes()[i], b'+' | b'-') && s.as_bytes()[i + 3] == b':'
                })
            })
        })
        .ok_or(BAD)?;
    if base.as_bytes().get(10) != Some(&b'T')
        || !(base.len() == 19 || ((21..=26).contains(&base.len()) && base.as_bytes()[19] == b'.'))
    {
        return Err(BAD);
    }
    s.parse().map_err(|_| BAD)
}
pub(super) fn rubric(v: &Value) -> Result<()> {
    let criteria = v.as_array().ok_or(BAD)?;
    if !(1..=20).contains(&criteria.len()) {
        return Err(BAD);
    }
    let mut labels = BTreeSet::new();
    for c in criteria {
        fields(c, &["label", "levels"])?;
        let levels = c["levels"].as_array().ok_or(BAD)?;
        if !labels.insert(string(c, "label", 1, 160)?.to_lowercase())
            || !(2..=8).contains(&levels.len())
        {
            return Err(BAD);
        }
        let mut names = BTreeSet::new();
        let mut last = -1;
        for l in levels {
            fields(l, &["label", "points"])?;
            let points = number(&l["points"], 0, 1000)?;
            if !names.insert(string(l, "label", 1, 160)?.to_lowercase())
                || points <= last
                || (last == -1 && points != 0)
            {
                return Err(BAD);
            }
            last = points;
        }
    }
    Ok(())
}
pub(super) async fn record(
    db: &mut PgConnection,
    s: &Scope,
    action: &str,
    key: &str,
    result: &str,
) -> Result<()> {
    audit(
        db,
        &format!("course_assignment.{action}"),
        &s.run,
        Some(json!({"assignment_id":key,"action_id":result})),
    )
    .await
}
pub(super) async fn execute(db: &mut PgConnection, p: Input) -> Result<Value> {
    let key = id(&p.p_assignment_id)?;
    let action = p.p_action.as_str();
    let v = &p.p_payload;
    let expected = p.p_expected_version;
    if expected < 0 || size(v) > 65536 {
        return Err(BAD);
    }
    let allowed: &[&str] = match action {
        "save" => &["title", "instructions", "due_at", "max_attempts", "rubric"],
        "publish" => &[],
        "extend" => &["user_id", "due_at"],
        "submit" => &["file_version_id"],
        "save_team" => &[
            "team_id",
            "title",
            "member_ids",
            "due_at",
            "max_attempts",
            "rubric",
        ],
        "remove_team" => &["team_id"],
        "review" => &["attempt_id", "state", "scores", "feedback", "private_note"],
        "import_reviews" => &["rows"],
        _ => return Err(BAD),
    };
    fields(v, allowed)?;
    let s = Scope::load(db, &p.p_run_id, true).await?;
    setting(db, "assignment", &key).await?;
    if action != "submit"
        && !(s.staff || (s.editor && matches!(action, "save" | "publish" | "extend")))
    {
        return Err(DENIED);
    }
    let head = dao::head(db, &key).await?;
    let (version, published): (i32, Option<i32>) = match head {
        Some(values) => values,
        None if action == "save" => (0, None),
        None => return Err(DENIED),
    };
    let mut result = key.clone();
    match action {
        "save" => save(db, &s, &key, v, version, expected).await?,
        "publish" => {
            if version != expected {
                return Err(STALE);
            }
            if published == Some(version) {
                return Ok(json!({"id":key}));
            }
            if due(db, &key, version).await? <= jiff::Timestamp::now() {
                return Err(BAD);
            }
            let notice = published.is_none().then_some(Notice::Assignment(&key));
            if let Some(notice) = notice {
                notice.arm(db, &s.run).await?;
            }
            if !dao::publish(db, version).await? {
                return Err(STALE);
            }
            if let Some(notice) = notice {
                notice.emit(db, &key).await?;
            }
        }
        "extend" => {
            let user = value_id(v, "user_id")?;
            let next = deadline(&v["due_at"])?;
            if user == s.actor
                || next <= jiff::Timestamp::now()
                || next <= due(db, &key, published.ok_or(BAD)?).await?
            {
                return Err(BAD);
            }
            let prior = assignments::current_extension(db, &user).await?;
            if prior.as_ref().map_or(0, |x| x.0) != expected {
                return Err(STALE);
            }
            if let Some((_, at)) = prior
                && at >= next
            {
                return Err(BAD);
            }
            dao::extend(
                db,
                &key,
                &user,
                expected.checked_add(1).ok_or(STALE)?,
                utc(next),
            )
            .await?;
        }
        "submit" => {
            let publication = published.ok_or(DENIED)?;
            if !s.learner {
                return Err(DENIED);
            }
            let file = value_id(v, "file_version_id")?;
            let previous = dao::previous_attempt(db, &file).await?;
            if let Some(existing) = previous {
                return Ok(json!({"id":existing}));
            }
            s.upload(db).await?;
            let end = due(db, &key, publication).await?;
            let state = assignments::eligibility(db, &s, &key, end).await?;
            if !state.allowed {
                return Err(DENIED);
            }
            if expected != publication {
                return Err(STALE);
            }
            setting(db, "file", &file).await?;
            dao::intake(db, publication).await?.ok_or(DENIED)?;
            let name = dao::file_name(db).await?.ok_or(DENIED)?;
            require(db, crate::invoice_repository::row_dao::cw_submit_document()).await?;
            result = dao::submit_attempt(
                db,
                dao::SubmitAttemptArgs {
                    key: &key,
                    version: publication,
                    attempt: state.attempt + 1,
                    file: &file,
                    name: &name,
                    team: state.team,
                    rubric: state.rubric,
                },
            )
            .await?;
        }
        "save_team" | "remove_team" => {
            result = teams::change(db, &key, v, expected, action == "remove_team").await?
        }
        "review" => result = reviews::review(db, &s, v, expected, None).await?,
        "import_reviews" if expected == 0 => return reviews::import(db, &s, &key, v).await,
        _ => return Err(BAD),
    }
    record(db, &s, action, &key, &result).await?;
    Ok(json!({"id":result}))
}
async fn due(db: &mut PgConnection, key: &str, version: i32) -> Result<Timestamp> {
    let s = dao::due(db, key, version).await?.ok_or(BAD)?;
    stamp(&s)
}
async fn save(
    db: &mut PgConnection,
    s: &Scope,
    key: &str,
    v: &Value,
    version: i32,
    expected: i32,
) -> Result<()> {
    let title = string(v, "title", 1, 160)?;
    let instructions = string(v, "instructions", 1, 8000)?;
    let limit = match &v["max_attempts"] {
        Value::String(s) if matches!(s.as_bytes(), [b'1'..=b'9'] | [b'1', b'0']) => {
            s.parse::<i32>().map_err(|_| BAD)?
        }
        value => number(value, 1, 10)?,
    };
    let deadline = deadline(&v["due_at"])?;
    rubric(&v["rubric"])?;
    if version != expected {
        return Err(STALE);
    }
    let next = version.checked_add(1).ok_or(STALE)?;
    if version == 0 {
        if dao::at_assignment_limit(db).await? {
            return Err(ReadError::TooLarge);
        }
        dao::create_task(db, key, &s.run).await?;
    } else {
        if !dao::bump(db, next, version).await? {
            return Err(STALE);
        }
    }
    dao::create_definition(
        db,
        dao::CreateDefinitionArgs {
            key,
            version: next,
            title,
            instructions,
            due: utc(deadline),
            max: limit,
            rubric: v["rubric"].to_string(),
        },
    )
    .await?;
    Ok(())
}
