use super::*;
mod wire_read_dao;
pub(in crate::invoice_repository) use dao::quiz_slot_signatures;
use wire_read_dao as dao;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "StartCourseQuizPoolInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Draw {
    p_run_id: String,
    p_quiz_version: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveCourseQuizDraftInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Draft {
    p_run_id: String,
    p_quiz_version: i32,
    p_attempt_number: i32,
    p_request_id: String,
    p_expected_revision: i32,
    #[cfg_attr(feature = "ts-bindings", ts(type = "Array<number | null>"))]
    p_answers: Value,
}
struct Attempt {
    run: String,
    number: i32,
    counts: Vec<i32>,
    draw: Option<i32>,
    selection: Option<(String, Vec<i32>)>,
}

pub(super) fn shuffle<T>(values: &mut [T]) -> Result<()> {
    for i in (1..values.len()).rev() {
        let width = (i + 1) as u32;
        let high = u32::MAX - u32::MAX % width;
        loop {
            let mut bytes = [0u8; 4];
            getrandom::fill(&mut bytes).map_err(|_| INVALID)?;
            let n = u32::from_ne_bytes(bytes);
            if n < high {
                values.swap(i, (n % width) as usize);
                break;
            }
        }
    }
    Ok(())
}

async fn attempt(db: &mut PgConnection, run: &str, version: i32) -> Result<Attempt> {
    let observed = jiff::Timestamp::now();
    check(version > 0)?;
    let a = lock(db, run, false).await?;
    crate::invoice_repository::context_dao::Lock::key(format!(
        "quiz-attempt:{}:{}",
        a.run, a.actor
    ))
    .acquire(&mut *db)
    .await?;
    // No option text or answer key crosses this boundary. A malformed
    // shape or oversized bank cannot create a partial draw.
    let shape = dao::shape(db, version).await?;
    let first = shape.first().ok_or(CONFLICT)?;
    let max: i32 = first.try_get("max_attempts")?;
    let draw: Option<i32> = first.try_get("draw_count")?;
    // Session times are independent of the number of question options.
    let mut started = false;
    dao::slots(db, |row| {
        if let Some(raw) = row.try_get::<Option<&str>, _>("starts_at")? {
            started |= stamp(raw)? <= observed;
        }
        Ok(())
    })
    .await?;
    check(started)?;
    let pairs = shape
        .iter()
        .map(|row| {
            Ok((
                row.try_get("question_ordinal")?,
                row.try_get("option_ordinal")?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let counts = layout::counts(pairs)?;
    if draw.is_some_and(|n| n < 1 || n as usize >= counts.len()) {
        return Err(INVALID);
    }
    let past = dao::accepted(db, version).await?;
    if past.len() >= max as usize || past.contains(&true) {
        return Err(CONFLICT);
    }
    let number = past.len() as i32 + 1;
    let selection = dao::selection(db, version, number).await?;
    if let Some((_, positions)) = &selection {
        layout::selection(positions, draw.ok_or(INVALID)?, counts.len())?;
    }
    Ok(Attempt {
        run: a.run,
        number,
        counts,
        draw,
        selection,
    })
}

pub(super) async fn start(db: &mut PgConnection, p: Draw) -> Result<Value> {
    let a = attempt(db, &p.p_run_id, p.p_quiz_version).await?;
    let count = a.draw.ok_or(BAD)?;
    let request = if let Some((key, _)) = a.selection {
        key
    } else {
        let mut positions: Vec<i32> = (0..a.counts.len() as i32).collect();
        shuffle(&mut positions)?;
        positions.truncate(count as usize);
        dao::draw(db, &a.run, p.p_quiz_version, a.number, positions).await?
    };
    Ok(json!({"request_id":request,"attempt_number":a.number}))
}

pub(super) async fn draft(db: &mut PgConnection, p: Draft) -> Result<Value> {
    check((1..=10).contains(&p.p_attempt_number) && p.p_expected_revision >= 0)?;
    let request = id(&p.p_request_id)?;
    let answers = p.p_answers.as_array().ok_or(BAD)?;
    let a = attempt(db, &p.p_run_id, p.p_quiz_version).await?;
    if a.number != p.p_attempt_number {
        return Err(CONFLICT);
    }
    let counts = if a.draw.is_some() {
        let (key, positions) = a.selection.ok_or(CONFLICT)?;
        if key != request {
            return Err(CONFLICT);
        }
        positions
            .iter()
            .map(|pos| a.counts.get(*pos as usize).copied().ok_or(INVALID))
            .collect::<Result<Vec<_>>>()?
    } else {
        a.counts
    };
    check(answers.len() == counts.len())?;
    for (value, count) in answers.iter().zip(counts) {
        if !value.is_null() {
            number(value, 0, (count - 1).min(5))?;
        }
    }
    let prior = dao::prior(db, p.p_quiz_version).await?;
    let expected = p.p_expected_revision;
    let next = expected.checked_add(1).ok_or(BAD)?;
    if let Some((attempt, key, revision, saved)) = prior {
        if attempt != a.number || key != request {
            return Err(CONFLICT);
        }
        if (expected..=next).contains(&revision) && decode(&saved)? == p.p_answers {
            return Ok(json!(revision));
        }
        if revision != expected {
            return Err(CONFLICT);
        }
        dao::update(db, p.p_quiz_version, next, p.p_answers.to_string()).await?;
    } else {
        if expected != 0 {
            return Err(CONFLICT);
        }
        crate::invoice_repository::insert_dao::assess_own_draft(
            db,
            a.run,
            p.p_quiz_version,
            a.number,
            request,
            p.p_answers.to_string(),
        )
        .await?;
    }
    Ok(json!(next))
}
