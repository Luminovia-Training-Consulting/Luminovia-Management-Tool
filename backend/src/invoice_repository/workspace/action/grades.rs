use super::*;
use crate::invoice_repository::grading::quiz;
use sqlx::Row;
use std::collections::{BTreeMap, HashSet};
fn bands(p: &Value) -> Result<Value> {
    let input = p["bands"].as_array().ok_or(BAD)?;
    if p.as_object().ok_or(BAD)?.len() != 2 {
        return Err(BAD);
    }
    match string(&p["scheme"])? {
        "percentage" if input.is_empty() => return Ok(json!([])),
        "bands" if (2..=10).contains(&input.len()) => (),
        _ => return Err(BAD),
    }
    let mut labels = HashSet::new();
    let mut sorted = BTreeMap::new();
    for item in input {
        let min = item["minimum"].as_u64().ok_or(BAD)?;
        let name = line(&item["label"], 1, 80)?;
        if item.as_object().ok_or(BAD)?.len() != 2
            || min > 100
            || !labels.insert(name.to_lowercase())
            || sorted.insert(min, name).is_some()
        {
            return Err(BAD);
        }
    }
    if !sorted.contains_key(&0) {
        return Err(BAD);
    }
    Ok(Value::Array(
        sorted
            .into_iter()
            .rev()
            .map(|(minimum, label)| json!({"minimum":minimum,"label":label}))
            .collect(),
    ))
}
pub(super) async fn execute(db: &mut PgConnection, c: &Change<'_>) -> Result<Value> {
    require(c.has("staff"))?;
    if c.expected < 0 {
        return Err(BAD);
    }
    serial(db, format!("course-gradebook:{}", c.run)).await?;
    let policy_revision = crate::invoice_repository::ordered_rows::number(
        &mut *db,
        sqlx::query("select version from private.ws_edit_policies"),
    )
    .await?;
    let policy: Option<(i32, String, String)> = if let Some(version) = policy_revision {
        sqlx::query_as(
            "select version,scheme,bands::text from private.ws_edit_policies where version=$1",
        )
        .bind(version)
        .fetch_optional(&mut *db)
        .await?
    } else {
        None
    };
    if policy.as_ref().map_or(0, |p| p.0) != c.expected {
        return Err(STALE);
    }
    let p = c.data;
    if c.kind == "gradebook_policy" {
        let next = c.expected.checked_add(1).ok_or(BAD)?;
        let canonical = bands(p)?;
        sqlx::query("insert into private.ws_edit_policies(run_id,version,scheme,bands,created_by) values($1::text::uuid,$2,$3,$4::text::jsonb,auth.uid())").bind(c.run).bind(next).bind(string(&p["scheme"])?).bind(canonical.to_string()).execute(&mut *db).await?;
        audit(
            db,
            "course.gradebook_policy_published",
            c.run,
            json!({"version":next,"scheme":p["scheme"]}),
        )
        .await?;
        return Ok(json!({"version":next}));
    }
    let (_, scheme, bands_json) = policy.ok_or(BAD)?;
    if p.as_object().ok_or(BAD)?.len() != 4 {
        return Err(BAD);
    }
    let user = key(&p["user_id"])?;
    let reason = string(&p["reason"])?.trim_matches(' ');
    let expected = p["expected_revision"]
        .as_u64()
        .filter(|n| *n < 1_000_000_000)
        .ok_or(BAD)?;
    sqlx::query("select set_config('luminovia.ws_user',$1,true)")
        .bind(&user)
        .execute(&mut *db)
        .await?;
    lock(db, "select user_id from private.ws_lock_enrolled for share").await?;
    let publish = c.kind == "gradebook_publish";
    let best = if publish {
        let chosen = key(&p["attempt_id"])?;
        serial(db, format!("quiz-attempt:{}:{user}", c.run)).await?;
        sqlx::query("select version from private.ws_edit_quiz for share")
            .fetch_optional(&mut *db)
            .await?;
        let best = quiz::Source::Publication.best(db).await?.ok_or(STALE)?;
        if best.try_get::<&str, _>("id")? != chosen {
            return Err(STALE);
        }
        Some(best)
    } else {
        None
    };
    let prior = crate::invoice_repository::ordered_rows::latest(&mut *db,
        sqlx::query("select revision,attempt_id::text as id,quiz_version,source_score as score,source_passed as passed from private.ws_edit_grades"), "revision").await?;
    let prior_revision = prior
        .as_ref()
        .map(|r| r.try_get::<i32, _>("revision"))
        .transpose()?
        .unwrap_or_default();
    if i64::from(prior_revision) != i64::try_from(expected).map_err(|_| BAD)? {
        return Err(STALE);
    }
    let reason = if prior.is_some() {
        if !(3..=500).contains(&reason.chars().count()) {
            return Err(BAD);
        }
        Some(reason)
    } else {
        None
    };
    let basis = best.or(prior).ok_or(BAD)?;
    let revision = i32::try_from(expected + 1).map_err(|_| BAD)?;
    let score: i32 = basis.try_get("score")?;
    let attempt: &str = basis.try_get("id")?;
    let quiz_version: i32 = basis.try_get("quiz_version")?;
    let passed: bool = basis.try_get("passed")?;
    let thresholds = decode(bands_json)?;
    let (percent, label) = mark(
        &scheme,
        &thresholds,
        score,
        if publish {
            None
        } else {
            Some(string(&p["grade_value"])?.trim_matches(' '))
        },
    )?;
    sqlx::query("insert into private.ws_edit_grades(run_id,user_id,revision,attempt_id,quiz_version,source_score,source_passed,policy_version,grade_percent,grade_label,correction_reason,created_by) values($1::text::uuid,$2::text::uuid,$3,$4::text::uuid,$5,$6,$7,$8,$9,$10,$11,auth.uid())")
.bind(c.run).bind(&user).bind(revision).bind(attempt).bind(quiz_version).bind(score).bind(passed).bind(c.expected).bind(percent).bind(label).bind(reason).execute(&mut *db).await?;
    let event = if publish {
        "course.gradebook_grade_published"
    } else {
        "course.gradebook_grade_corrected"
    };
    audit(db,event,c.run,json!({"user_id":user,"revision":revision,"attempt_id":attempt,"policy_version":c.expected})).await?;
    Ok(json!({"revision":revision}))
}
fn mark<'a>(
    scheme: &str,
    thresholds: &'a Value,
    score: i32,
    correction: Option<&str>,
) -> Result<(Option<i32>, Option<&'a str>)> {
    if scheme == "percentage" {
        let number = match correction {
            None => score,
            Some(s)
                if (s == "100" || (1..=2).contains(&s.len()))
                    && s.bytes().all(|b| b.is_ascii_digit()) =>
            {
                s.parse().map_err(|_| BAD)?
            }
            _ => return Err(BAD),
        };
        return Ok((Some(number), None));
    }
    let Some(correction) = correction else {
        return Ok((None, Some(quiz::label(thresholds, score)?.ok_or(BAD)?)));
    };
    for band in thresholds.as_array().ok_or(INVALID)? {
        let label = string(&band["label"])?;
        if label == correction {
            return Ok((None, Some(label)));
        }
    }
    Err(BAD)
}
