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
    sqlx::query("select learner_id from private.assess_text_submitted where exam_revision=$1 and learner_id=$2::text::uuid for share")
 .bind(e.revision).bind(&target).fetch_optional(&mut *db).await?.ok_or(if import{CONFLICT}else{DENIED})?;
    let latest = crate::invoice_repository::ordered_rows::number(
        db,
        sqlx::query(
            "select revision from private.assess_text_review
 where exam_revision=$1 and learner_id=$2::text::uuid for update",
        )
        .bind(e.revision)
        .bind(&target),
    )
    .await?;
    let head: Option<(i32, String, String, bool, Option<bool>)> = if let Some(revision) = latest {
        sqlx::query_as("select revision,points::text,feedback,released_at is not null,assessed_by=auth.uid()
            from private.assess_text_review where exam_revision=$1 and learner_id=$2::text::uuid and revision=$3 for update")
            .bind(e.revision).bind(&target).bind(revision).fetch_optional(&mut *db).await?
    } else {
        None
    };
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
            sqlx::query("update private.assess_text_review set released_at=$4::text::timestamptz,released_by=auth.uid()
 where exam_revision=$1 and learner_id=$2::text::uuid and revision=$3 and released_at is null returning revision")
 .bind(e.revision).bind(&target).bind(revision).bind(now).fetch_optional(&mut *db).await?.ok_or(CONFLICT)?;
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
    sqlx::query("insert into private.assess_text_review(run_id,exam_revision,learner_id,revision,points,feedback,assessed_by)
 values($1::text::uuid,$2,$3::text::uuid,$4,$5::text::jsonb,$6,auth.uid())")
 .bind(&a.run).bind(e.revision).bind(target).bind(next).bind(v["points"].to_string()).bind(feedback).execute(db).await?;
    Ok(next)
}
