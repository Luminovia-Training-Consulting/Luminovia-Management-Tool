use super::*;
use std::collections::BTreeMap;
mod wire_read_dao;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveCourseExamGradesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Save {
    p_run_id: String,
    p_scores: Value,
    p_version: i32,
    p_publish: bool,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ImportCourseExamGradesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Import {
    p_run_id: String,
    p_rows: Value,
    p_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RowInput {
    participant_id: String,
    expected_score: Value,
    score: Value,
}

fn score(value: &Value) -> Result<i32> {
    let n = value.as_u64().ok_or(BAD)?;
    if n > 100 {
        return Err(BAD);
    }
    Ok(n as i32)
}

async fn begin(db: &mut PgConnection, run: &str, version: i32, input: &Value) -> Result<()> {
    if !lock(db, run, false).await?.grader() {
        return Err(DENIED);
    }
    let (end, current, published) = wire_read_dao::schedule(db).await?;
    if jiff::Timestamp::now() < extend(stamp(&end)?, allowances(db).await?.maximum)? {
        return Err(DENIED);
    }
    if current != version || published {
        return Err(STALE);
    }
    let wire = input.to_string();
    if wire.len() > 50000 || wire.contains("\\u0000") {
        return Err(BAD);
    }
    // Compact input is bounded in bytes, normalized JSONB text in characters.
    let source = crate::invoice_repository::canonical::jsonb(input, 4 * 50_000).ok_or(BAD)?;
    if source.chars().count() > 50_000 {
        return Err(BAD);
    }
    Ok(())
}

pub(super) async fn save(db: &mut PgConnection, input: Save) -> Result<Value> {
    let run = id(&input.p_run_id)?;
    begin(db, &run, input.p_version, &input.p_scores).await?;
    let mut scores = BTreeMap::new();
    for (key, value) in input.p_scores.as_object().ok_or(BAD)? {
        if scores.insert(id(key)?, score(value)?).is_some() {
            return Err(BAD);
        }
    }
    persist(db, &run, input.p_version, scores, input.p_publish).await?;
    Ok(Value::Bool(true))
}

pub(super) async fn import(db: &mut PgConnection, input: Import) -> Result<Value> {
    let run = id(&input.p_run_id)?;
    begin(db, &run, input.p_version, &input.p_rows).await?;
    let rows = input.p_rows.as_array().ok_or(BAD)?;
    if !(1..=200).contains(&rows.len()) {
        return Err(BAD);
    }
    let mut changes = BTreeMap::new();
    for row in rows {
        if !row.is_object() {
            return Err(BAD);
        }
        let entry: RowInput = serde_json::from_value(row.clone()).map_err(|_| BAD)?;
        let key = id(&entry.participant_id)?;
        let old = if entry.expected_score.is_null() {
            None
        } else {
            Some(score(&entry.expected_score)?)
        };
        let new = score(&entry.score)?;
        if old == Some(new) || changes.insert(key, (old, new)).is_some() {
            return Err(BAD);
        }
    }
    // Each lock class is acquired in the same UUID order. All candidates must
    // still be active and have exactly the reviewed mark, including null.
    let keys = changes.keys().cloned().collect::<Vec<_>>();
    dao::lock_import(db, &keys).await?;
    let actual = wire_read_dao::roster(db, &keys).await?;
    if actual.len() != keys.len()
        || actual.iter().any(|(key, value)| {
            changes
                .get(key)
                .is_none_or(|(expected, _)| expected != value)
        })
    {
        return Err(STALE);
    }
    let scores = changes
        .into_iter()
        .map(|(key, (_, new))| (key, new))
        .collect();
    persist(db, &run, input.p_version, scores, false).await?;
    Ok(json!(rows.len()))
}

async fn persist(
    db: &mut PgConnection,
    run: &str,
    version: i32,
    scores: BTreeMap<String, i32>,
    publish: bool,
) -> Result<()> {
    let (users, points): (Vec<_>, Vec<_>) = scores.into_iter().unzip();
    if !users.is_empty() {
        let expected = users.len();
        if dao::scores(db, run, users, points).await? != expected as u64 {
            return Err(BAD);
        }
    }
    if publish {
        let outcomes: Vec<(bool, bool)> =
            crate::invoice_repository::projection_dao::timed_roster_base_by_score()
                .record_all(&mut *db)
                .await?;
        if !outcomes.iter().any(|(scored, _)| *scored)
            || outcomes
                .iter()
                .any(|(scored, submitted)| !scored && *submitted)
        {
            return Err(BAD);
        }
    }
    let next = version.checked_add(1).ok_or(STALE)?;
    use crate::invoice_repository::exam_write_dao;
    let query = exam_write_dao::grade(
        next,
        version,
        publish.then(|| jiff::Timestamp::now().to_string()),
    );
    if exam_write_dao::execute(db, query).await? != 1 {
        return Err(STALE);
    }
    audit(
        db,
        run,
        if publish {
            "course_exam.grades_published"
        } else {
            "course_exam.grades_saved"
        },
        None,
    )
    .await
}
