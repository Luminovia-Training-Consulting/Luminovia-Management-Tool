use super::dao::{PendingReview, filter_locked_ids, insert_reviews, review_heads};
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
    let mut ordered = Vec::with_capacity(rows.len());
    let mut seen = BTreeSet::new();
    for row in rows {
        keys(row, &["learner_id", "points", "expected_revision"])?;
        let target = id(text(row, "learner_id")?)?;
        check(seen.insert(target.clone()))?;
        let revision = number(&row["expected_revision"], 0, 999999999)?;
        ordered.push((target, revision, row));
    }
    ordered.sort_by(|x, y| x.0.cmp(&y.0));
    import_reviews(db, a, e, ordered).await
}

async fn import_reviews(
    db: &mut PgConnection,
    a: &Access,
    e: &Paper,
    ordered: Vec<(String, i32, &Value)>,
) -> Result<i32> {
    let count = ordered.len();
    let targets: Vec<String> = ordered
        .iter()
        .map(|(target, _, _)| target)
        .take_while(|target| **target != a.actor)
        .cloned()
        .collect();
    if targets.is_empty() {
        return Err(CONFLICT);
    }
    let mut eligible = targets;
    for (view, col) in [
        ("assess_text_subjects", "id"),
        ("assess_text_participant", "user_id"),
        ("assess_text_member", "user_id"),
        ("assess_text_course", "user_id"),
    ] {
        eligible = filter_locked_ids(&mut *db, view, col, None, &eligible).await?;
        if eligible.is_empty() {
            return Err(CONFLICT);
        }
    }
    let submitted_ids = filter_locked_ids(
        &mut *db,
        "assess_text_submitted",
        "learner_id",
        Some(e.revision),
        &eligible,
    )
    .await?;
    if submitted_ids.is_empty() {
        return Err(CONFLICT);
    }
    let mut heads = review_heads(&mut *db, e.revision, &submitted_ids).await?;
    let submitted: BTreeSet<String> = submitted_ids.into_iter().collect();
    let mut inserts = Vec::with_capacity(count);
    for (target, expected_rev, row) in ordered {
        if target == a.actor || !submitted.contains(&target) {
            return Err(CONFLICT);
        }
        let (revision, old_points, old_feedback, released) =
            heads.remove(&target).unwrap_or_default();
        if expected_rev != revision || released {
            return Err(CONFLICT);
        }
        check(old_feedback.chars().count() <= 4000)?;
        let points = row["points"].as_array().ok_or(BAD)?;
        let questions = e.questions.as_array().ok_or(INVALID)?;
        check(points.len() == questions.len())?;
        for (value, question) in points.iter().zip(questions) {
            number(value, 0, number(&question["max_points"], 1, 999)?)?;
        }
        let next = expected_rev.checked_add(1).ok_or(INVALID)?;
        if revision > 0 && decode(&old_points)? == row["points"] {
            return Err(BAD);
        }
        inserts.push(PendingReview {
            learner_id: target,
            revision: next,
            points: row["points"].to_string(),
            feedback: old_feedback,
        });
    }
    insert_reviews(db, &a.run, e.revision, inserts).await?;
    Ok(count as i32)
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
    if target == a.actor {
        return Err(DENIED);
    }
    if !super::dao::submitted(db, e.revision, &target).await? {
        return Err(DENIED);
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
    keys(v, &["learner_id", "points", "feedback"])?;
    let feedback = text(v, "feedback")?;
    check(feedback.chars().count() <= 4000)?;
    let points = v["points"].as_array().ok_or(BAD)?;
    let questions = e.questions.as_array().ok_or(INVALID)?;
    check(points.len() == questions.len())?;
    for (value, question) in points.iter().zip(questions) {
        number(value, 0, number(&question["max_points"], 1, 999)?)?;
    }
    let next = expected.checked_add(1).ok_or(INVALID)?;
    if revision > 0
        && decode(&old_points)? == v["points"]
        && (expected..=next).contains(&revision)
        && old_feedback == feedback
    {
        return Ok(revision);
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
