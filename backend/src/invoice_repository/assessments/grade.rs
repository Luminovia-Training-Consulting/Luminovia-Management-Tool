use super::exam::Paper;
use super::*;
use crate::invoice_repository::learning_notices::Notice;

pub(super) async fn apply(
    db: &mut PgConnection,
    a: &Access,
    e: &Paper,
    action: &str,
    expected: i32,
    v: &Value,
) -> Result<i32> {
    if jiff::Timestamp::now() < e.deadline {
        return Err(CONFLICT);
    }
    if action != "import_reviews" {
        return review(db, a, e, action, expected, v).await;
    }
    keys(v, &["rows"])?;
    let rows = v["rows"].as_array().ok_or(BAD)?;
    check(
        expected == 0
            && (1..=25).contains(&rows.len())
            && canonical(&v["rows"]).chars().count() <= 50000,
    )?;
    let mut ordered = Vec::new();
    let mut seen = BTreeSet::new();
    for row in rows {
        keys(row, &["learner_id", "points", "expected_revision"])?;
        let target = id(text(row, "learner_id")?)?;
        check(seen.insert(target.clone()))?;
        let revision = number(&row["expected_revision"], 0, 999999999)?;
        ordered.push((target, revision, row));
    }
    ordered.sort_by(|x, y| x.0.cmp(&y.0));
    for (target, revision, row) in ordered {
        if target == a.actor || !written::subject(db, &target, false).await? {
            return Err(CONFLICT);
        }
        review(db, a, e, action, revision, row).await?;
    }
    Ok(rows.len() as i32)
}

async fn review(
    db: &mut PgConnection,
    a: &Access,
    e: &Paper,
    action: &str,
    expected: i32,
    v: &Value,
) -> Result<i32> {
    let target = id(text(v, "learner_id")?)?;
    let import = action == "import_reviews";
    if target == a.actor {
        return Err(DENIED);
    }
    if !super::dao::submitted(db, e.revision, &target).await? {
        return Err(if import { CONFLICT } else { DENIED });
    }
    let head = super::dao::review(db, e.revision, &target).await?;
    let (revision, old_points, old_feedback, released, mine) = head.unwrap_or_default();
    if action == "release" {
        keys(v, &["learner_id"])?;
        if revision == 0 || expected != revision {
            return Err(CONFLICT);
        }
        if !released {
            if e.second && mine == Some(true) {
                return Err(DENIED);
            }
            let notice = Notice::TextExam {
                learner: &target,
                exam_revision: e.revision,
                revision,
            };
            notice.arm(db, &a.run).await?;
            let now = jiff::Timestamp::now().to_string();
            crate::invoice_repository::mutation_dao::update_assess_text_review(
                &mut *db, e.revision, &target, revision, now,
            )
            .await?
            .ok_or(CONFLICT)?;
            notice.emit(db, &a.run).await?;
        }
        return Ok(revision);
    }
    let feedback = if import {
        if expected != revision || released {
            return Err(CONFLICT);
        }
        old_feedback.as_str()
    } else {
        keys(v, &["learner_id", "points", "feedback"])?;
        text(v, "feedback")?
    };
    check(feedback.chars().count() <= 4000)?;
    let points = v["points"].as_array().ok_or(BAD)?;
    let questions = e.questions.as_array().ok_or(INVALID)?;
    check(points.len() == questions.len())?;
    for (value, question) in points.iter().zip(questions) {
        number(value, 0, number(&question["max_points"], 1, 999)?)?;
    }
    let next = expected.checked_add(1).ok_or(INVALID)?;
    if revision > 0 && decode(&old_points)? == v["points"] {
        if import {
            return Err(BAD);
        }
        if (expected..=next).contains(&revision) && old_feedback == feedback {
            return Ok(revision);
        }
    }
    if expected != revision {
        return Err(CONFLICT);
    }
    crate::invoice_repository::insert_dao::assess_text_review(
        db,
        &a.run,
        e.revision,
        target,
        next,
        v["points"].to_string(),
        feedback,
    )
    .await?;
    Ok(next)
}
