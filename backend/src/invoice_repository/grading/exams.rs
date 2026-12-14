use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_run_id: String,
    p_revision: i32,
    p_after: Option<String>,
    p_as_of: Option<String>,
}
fn points(value: &Value) -> Result<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|n| *n >= 0 && *n <= i64::from(i32::MAX))
        .ok_or(INVALID)
}
pub(super) fn maximum(questions: &Value) -> Result<Option<i64>> {
    let items = array(questions)?;
    if items.is_empty() {
        return Ok(None);
    }
    items
        .iter()
        .map(|question| points(&question["max_points"]))
        .sum::<Result<i64>>()
        .map(Some)
}
pub(super) fn total(scores: &Value) -> Result<Option<i64>> {
    let values = array(scores)?;
    if values.is_empty() {
        return Ok(None);
    }
    values.iter().map(points).sum::<Result<i64>>().map(Some)
}
pub(super) async fn export(db: &mut PgConnection, q: Page) -> Result<Value> {
    if !Context::load(db, &q.p_run_id).await?.staff {
        return Err(DENIED);
    }
    if q.p_revision < 1 {
        return Err(BAD);
    }
    let after = q.p_after.as_deref().map(id).transpose()?;
    let now: String = sqlx::query_scalar("select statement_timestamp()::text")
        .fetch_one(&mut *db)
        .await?;
    let cutoff = if let Some(date) = q.p_as_of {
        let supplied = date.parse::<jiff::Timestamp>().map_err(|_| BAD)?;
        if supplied > super::super::period::stamp(&now)? {
            return Err(BAD);
        }
        sqlx::query_scalar("select ($1::text::timestamptz)::text")
            .bind(supplied.to_string())
            .fetch_one(&mut *db)
            .await?
    } else {
        now
    };
    let (questions, threshold): (String, i32) = sqlx::query_as(
        "select questions::text,pass_percent::int from private.grading_exams where revision=$1",
    )
    .bind(q.p_revision)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let max = maximum(&parse(&questions)?)?;
    let mut page=sqlx::query("select s.learner_id::text,s.display_name,s.submitted_at::text,g.revision::int,g.points::text,g.released_at::text
 from private.grading_submissions s join lateral(select revision,points,released_at from private.grading_scores
 where exam_revision=s.exam_revision and learner_id=s.learner_id and released_at<=$3::text::timestamptz order by revision desc limit 1) g on true
 where s.exam_revision=$1 and ($2::text is null or s.learner_id>$2::text::uuid) order by s.learner_id limit 101")
 .bind(q.p_revision).bind(after).bind(&cutoff).fetch_all(db).await?;
    let more = page.len() > 100;
    page.truncate(100);
    let mut rows = Vec::new();
    for r in page {
        let score = total(&parse(&text(&r, "points")?)?)?;
        let passed = score
            .zip(max)
            .map(|(n, m)| i128::from(n) * 100 >= i128::from(m) * i128::from(threshold));
        rows.push(json!({"learner_id":text(&r,"learner_id")?,"name":text(&r,"display_name")?,"submitted_at":time(&r,"submitted_at")?,
 "grade_revision":int(&r,"revision")?,"score":score,"max_points":max,"passed":passed,"released_at":time(&r,"released_at")?}));
    }
    let next = rows.last().filter(|_| more).map(|r| &r["learner_id"]);
    Ok(json!({"as_of":instant(&cutoff)?,"next":next,"rows":rows}))
}
