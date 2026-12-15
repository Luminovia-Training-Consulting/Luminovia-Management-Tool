use super::*;
fn list(value: &Value) -> Result<&[Value]> {
    value.as_array().map(Vec::as_slice).ok_or(INVALID)
}
fn points(v: &Value) -> Result<i64> {
    v.as_i64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|x| *x >= 0)
        .ok_or(INVALID)
}
pub(super) async fn exam(db: &mut PgConnection) -> Result<Value> {
    let mut heads = sqlx::query_as::<_, (i32, i32)>(
        "select exam_revision::int,review_revision::int from private.paths_exam",
    )
    .fetch(&mut *db);
    let mut latest = None;
    while let Some(row) = std::future::poll_fn(|cx| heads.as_mut().poll_next(cx)).await {
        latest = latest.max(Some(row?));
    }
    drop(heads);
    let Some((exam, grade)) = latest else {
        return Ok(Value::Null);
    };
    let result=sqlx::query("select exam_revision::int,review_revision::int,title,questions::text,points::text from private.paths_exam where exam_revision=$1 and review_revision=$2")
 .bind(exam).bind(grade).fetch_optional(db).await?;
    let Some(r) = result else {
        return Ok(Value::Null);
    };
    let score = list(&parse(&text(&r, "points")?)?)?
        .iter()
        .map(points)
        .sum::<Result<i64>>()?;
    let maximum = list(&parse(&text(&r, "questions")?)?)?
        .iter()
        .map(|question| points(&question["max_points"]))
        .sum::<Result<i64>>()?;
    Ok(
        json!({"exam_revision":r.try_get::<i32,_>("exam_revision")?,"review_revision":r.try_get::<i32,_>("review_revision")?,"title":text(&r,"title")?,"score":score,"max_points":maximum}),
    )
}
// Preserve percentage rounding at the final quotient. Rubric and score values
// share the same scale, including decimal points in released reviews.
fn units(value: &Value) -> Result<i64> {
    let raw = value.to_string();
    super::super::records::cents(value.as_str().unwrap_or(&raw))
}
pub(super) async fn assignments(db: &mut PgConnection, key: Option<&str>) -> Result<Vec<Value>> {
    use super::super::attempt_history::{self, Scope};
    let rows = attempt_history::load(db, Scope::Path(key)).await?;
    let mut options = Vec::new();
    for r in rows {
        let rubric = optional(&r, "team_rubric")?.unwrap_or(text(&r, "rubric")?);
        let mut max = 0i64;
        for criterion in list(&parse(&rubric)?)? {
            let mut highest = 0;
            for level in list(&criterion["levels"])? {
                highest = highest.max(units(&level["points"])?)
            }
            max = max.checked_add(highest).ok_or(INVALID)?;
        }
        let scores = parse(&text(&r, "scores")?)?;
        let scores = list(&scores)?;
        if scores.is_empty() || max == 0 {
            continue;
        }
        let total = scores.iter().map(units).sum::<Result<i64>>()?;
        let hundredths = (i128::from(total) * 10000 + i128::from(max) / 2) / i128::from(max);
        options.push(json!({"assignment_id":text(&r,"id")?,"attempt_id":text(&r,"attempt_id")?,"review_version":r.try_get::<i32,_>("version")?,"title":text(&r,"title")?,"score":hundredths as f64/100.0}));
    }
    Ok(options)
}

async fn checked_assignment(db: &mut PgConnection, data: &Value) -> Result<Value> {
    let Some(want) = data.get("assignment_evidence") else {
        return Ok(Value::Null);
    };
    fields(want, &["assignment_id", "attempt_id", "review_version"])?;
    let key = id(string(want, "assignment_id")?)?;
    string(want, "attempt_id")?;
    if !want["review_version"].is_number() {
        return Err(BAD);
    }
    let result = assignments(db, Some(&key)).await?.pop().ok_or(STALE)?;
    for field in ["assignment_id", "attempt_id", "review_version"] {
        if want[field] != result[field] {
            return Err(STALE);
        }
    }
    Ok(result)
}
async fn checked_exam(db: &mut PgConnection, data: &Value) -> Result<Value> {
    let Some(want) = data.get("text_exam_evidence") else {
        return Ok(Value::Null);
    };
    fields(want, &["exam_revision", "review_revision"])?;
    if !want["exam_revision"].is_number() || !want["review_revision"].is_number() {
        return Err(BAD);
    }
    let result = exam(db).await?;
    if want["exam_revision"] != result["exam_revision"]
        || want["review_revision"] != result["review_revision"]
    {
        return Err(STALE);
    }
    Ok(result)
}
async fn subject(db: &mut PgConnection, person: &str) -> Result<()> {
    scope(db, "", "", person).await?;
    sqlx::query("select id from private.path_skill_profile for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select user_id from private.path_skill_role for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select user_id from private.path_skill_placement for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select user_id from private.path_skill_enrol for share")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
pub(super) async fn decide(
    db: &mut PgConnection,
    run: &str,
    data: &Value,
    expected: i32,
) -> Result<Value> {
    fields(
        data,
        &[
            "pin_revision",
            "user_id",
            "competency_id",
            "level_id",
            "evidence_note",
            "include_quiz",
            "assignment_evidence",
            "text_exam_evidence",
        ],
    )?;
    let revision = number(data, "pin_revision", 1)?;
    let user = id(string(data, "user_id")?)?;
    let skill = id(string(data, "competency_id")?)?;
    let level = id(string(data, "level_id")?)?;
    let note = string(data, "evidence_note")?.trim_matches(' ');
    let include = data["include_quiz"].as_bool().ok_or(BAD)?;
    let (current, pinned) = competency::pin(db).await?;
    if revision != current {
        return Err(STALE);
    }
    subject(db, &user).await?;
    if pinned.is_null() {
        return Err(DENIED);
    }
    if !(3..=1500).contains(&note.chars().count()) {
        return Err(BAD);
    }
    competency::find(&pinned["content"], "competencies", &skill)?;
    competency::find(&pinned["content"], "levels", &level)?;
    let quiz: Option<String> = if include {
        let attempt = crate::invoice_repository::grading::quiz::Source::Competency
            .best(db)
            .await?
            .ok_or(BAD)?;
        Some(text(&attempt, "id")?)
    } else {
        None
    };
    let assignment = checked_assignment(db, data).await?;
    let exam = checked_exam(db, data).await?;
    let previous=super::super::ordered_rows::latest(db,sqlx::query("select revision::int,level_id::text,evidence_note,quiz_id::text,assignment_evidence::text,text_exam_evidence::text from private.paths_decisions where pin_revision=$1 and competency_id=$2::text::uuid")
 .bind(revision).bind(&skill),"revision").await?;
    let next = expected.checked_add(1).ok_or(STALE)?;
    if let Some(row) = previous {
        let version: i32 = row.try_get("revision")?;
        if version == next
            && text(&row, "level_id")? == level
            && text(&row, "evidence_note")? == note
            && optional(&row, "quiz_id")? == quiz
            && competency::snapshot(&row, "assignment_evidence")? == assignment
            && competency::snapshot(&row, "text_exam_evidence")? == exam
        {
            return Ok(json!({"revision":next}));
        }
        if version != expected {
            return Err(STALE);
        }
    } else if expected != 0 {
        return Err(STALE);
    }
    sqlx::query("insert into private.path_skill_decisions(run_id,pin_revision,user_id,competency_id,revision,level_id,evidence_note,quiz_attempt_id,created_by,assignment_evidence,text_exam_evidence)
 values($1::text::uuid,$2,$3::text::uuid,$4::text::uuid,$5,$6::text::uuid,$7,$8::text::uuid,auth.uid(),$9::text::jsonb,$10::text::jsonb)")
 .bind(run).bind(revision).bind(user).bind(skill).bind(next).bind(level).bind(note).bind(quiz)
 .bind((!assignment.is_null()).then(||assignment.to_string())).bind((!exam.is_null()).then(||exam.to_string())).execute(db).await?;
    Ok(json!({"revision":next}))
}
