use super::*;
use std::collections::BTreeMap;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_run_id: String,
    p_scores: Value,
    p_version: i32,
    p_publish: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Import {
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
    let (end, current, published): (String, i32, bool) = sqlx::query_as(
        "select ends_at::text,version,published from private.timed_schedule_base where required",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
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
    for sql in [
        "select id from private.timed_import_profiles where id=any($1::text[]::uuid[]) order by id for share",
        "select user_id from private.timed_import_roles where user_id=any($1::text[]::uuid[]) order by user_id for share",
        "select user_id from private.timed_import_members where user_id=any($1::text[]::uuid[]) order by user_id for share",
        "select user_id from private.timed_import_enrolments where user_id=any($1::text[]::uuid[]) order by user_id for share",
    ] {
        if sqlx::query(sql)
            .bind(&keys)
            .fetch_all(&mut *db)
            .await?
            .len()
            != keys.len()
        {
            return Err(STALE);
        }
    }
    let actual:Vec<(String,Option<i32>)>=sqlx::query_as(
 "select participant_id::text,score::integer from private.timed_roster_base where participant_id=any($1::text[]::uuid[])")
 .bind(&keys).fetch_all(&mut *db).await?;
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
        let written=sqlx::query("insert into private.timed_grade_results(run_id,participant_id,score)
 select $1::text::uuid,input.id,input.score from unnest($2::text[]::uuid[],$3::integer[]) input(id,score)
 join private.timed_roster_base r on r.participant_id=input.id where true
 on conflict(run_id,participant_id) do update set score=excluded.score")
 .bind(run).bind(&users).bind(points).execute(&mut *db).await?;
        if written.rows_affected() != users.len() as u64 {
            return Err(BAD);
        }
    }
    if publish {
        let outcomes: Vec<(bool, bool)> = sqlx::query_as(
            "select score is not null,submitted_at is not null from private.timed_roster_base",
        )
        .fetch_all(&mut *db)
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
    let query = if publish {
        crate::invoice_repository::business_activity::UPDATED_TIMED_GRADE_EXAM
    } else {
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_TIMED_GRADE_EXAM
    };
    let statement = sqlx::query(query).bind(next).bind(version);
    let statement = if publish {
        statement.bind(jiff::Timestamp::now().to_string())
    } else {
        statement
    };
    let changed = statement.execute(&mut *db).await?;
    if changed.rows_affected() != 1 {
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
