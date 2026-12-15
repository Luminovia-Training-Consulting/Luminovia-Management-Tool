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
    // Use one microsecond-precision cursor across all pages. No database
    // round trip is needed to format the requested instant for the next page.
    use super::super::period::{calendar_precision, utc};
    let now = jiff::Timestamp::now();
    let cutoff = if let Some(date) = q.p_as_of {
        let supplied = date.parse::<jiff::Timestamp>().map_err(|_| BAD)?;
        if supplied > now {
            return Err(BAD);
        }
        utc(calendar_precision(supplied)?)
    } else {
        utc(calendar_precision(now)?)
    };
    let (questions, threshold): (String, i32) = sqlx::query_as(
        "select questions::text,pass_percent::int from private.grading_exams where revision=$1",
    )
    .bind(q.p_revision)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let max = maximum(&parse(&questions)?)?;
    // Limit people, then choose the last review released by the cutoff for each person.
    let mut scores=sqlx::query(
        "select s.learner_id::text,s.display_name,s.submitted_at::text,g.revision::int,g.points::text,g.released_at::text
         from (select learner_id,display_name,submitted_at,exam_revision from private.grading_submissions s
               where s.exam_revision=$1 and ($2::text is null or s.learner_id>$2::text::uuid)
               and exists(select from private.grading_scores r where r.exam_revision=s.exam_revision
                   and r.learner_id=s.learner_id and r.released_at<=$3::text::timestamptz)
               order by s.learner_id limit 101) s
         join private.grading_scores g on g.learner_id=s.learner_id and g.exam_revision=s.exam_revision
         where g.released_at<=$3::text::timestamptz ")
        .bind(q.p_revision).bind(after).bind(&cutoff).fetch(db);
    let mut latest = std::collections::BTreeMap::<String, (i32, PgRow)>::new();
    while let Some(row) = std::future::poll_fn(|cx| scores.as_mut().poll_next(cx)).await {
        let row = row?;
        let key: &str = row.try_get("learner_id")?;
        let revision = int(&row, "revision")?;
        if latest.get(key).is_none_or(|(prior, _)| revision > *prior) {
            latest.insert(key.to_owned(), (revision, row));
        }
    }
    let mut page = latest.into_values().map(|(_, row)| row).collect::<Vec<_>>();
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
    Ok(json!({"as_of":cutoff,"next":next,"rows":rows}))
}
