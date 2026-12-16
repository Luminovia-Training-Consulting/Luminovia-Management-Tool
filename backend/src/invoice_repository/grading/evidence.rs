use super::*;
use score::Decimal;
pub(super) struct Evidence {
    pub data: Value,
    pub score: Option<Decimal>,
}
impl Evidence {
    fn new(data: Value, score: Option<Decimal>) -> Self {
        Self { data, score }
    }
}
fn numeric(value: &Value) -> Result<Decimal> {
    if let Some(s) = value.as_str() {
        Decimal::parse(s)
    } else {
        Decimal::parse(&value.to_string())
    }
}
fn quiz(r: &PgRow) -> Result<Evidence> {
    let source = int(r, "source_score")?;
    let default = marks::mark(&text(r, "scheme")?, &parse(&text(r, "bands")?)?, source)?;
    let label = optional(r, "grade_label")?;
    let original = default["grade_label"].as_str();
    let percent = optional(r, "grade_percent")?;
    let unscored = percent.is_none() && label.as_deref() != original;
    let score = if let Some(token) = percent {
        Some(Decimal::parse(&token)?)
    } else if original.is_some() && !unscored {
        Some(Decimal::integer(i64::from(source))?)
    } else {
        None
    };
    Ok(Evidence::new(
        json!({"revision":int(r,"revision")?,"attempt":text(r,"attempt_id")?,"quiz_version":int(r,"quiz_version")?,"unscored":unscored}),
        score,
    ))
}
fn written(r: &PgRow) -> Result<Evidence> {
    let num = exams::total(&parse(&text(r, "points")?)?)?;
    let den = exams::maximum(&parse(&text(r, "questions")?)?)?;
    let score = match (num, den) {
        (Some(n), Some(d)) if d > 0 => {
            Some(Decimal::integer(n)?.mul(100)?.div(Decimal::integer(d)?)?)
        }
        _ => None,
    };
    Ok(Evidence::new(
        json!({"revision":int(r,"review_revision")?,"exam_revision":int(r,"exam_revision")?}),
        score,
    ))
}
fn work_score(r: &PgRow) -> Result<Option<Decimal>> {
    let Some(scores) = optional(r, "scores")? else {
        return Ok(None);
    };
    let scores = parse(&scores)?;
    if array(&scores)?.is_empty() {
        return Ok(None);
    }
    let mut sum = Decimal::default();
    for point in array(&scores)? {
        sum = sum.add(numeric(point)?)?
    }
    let rubric = optional(r, "team_rubric")?.unwrap_or(text(r, "rubric")?);
    let mut max = Decimal::default();
    for criterion in array(&parse(&rubric)?)? {
        let mut highest = Decimal::default();
        for level in array(&criterion["levels"])? {
            let v = numeric(&level["points"])?;
            if v.greater(highest)? {
                highest = v
            }
        }
        max = max.add(highest)?;
    }
    if max.zero() {
        return Ok(None);
    }
    Ok(Some(sum.mul(100)?.div(max)?))
}
pub(super) async fn load(
    db: &mut PgConnection,
    keys: &[String],
) -> Result<HashMap<String, Evidence>> {
    let mut out = HashMap::new();
    let mut assignments = Vec::new();
    let (mut need_quiz, mut need_timed, mut need_written) = (false, false, false);
    for key in keys {
        match key.as_str() {
            "quiz" => need_quiz = true,
            "exam" => need_timed = true,
            "text_exam" => need_written = true,
            _ => assignments.push(key.clone()),
        }
    }
    if need_quiz || need_timed || need_written {
        // A newly published paper with no released score must invalidate the
        // older paper's score. Select numeric keys before reading question bodies.
        let mut keys = assessment_dao::revisions(db, need_quiz, need_timed, need_written);
        let (mut quiz_key, mut timed_key, mut paper) = (None, None, None);
        while let Some(row) = std::future::poll_fn(|cx| keys.as_mut().poll_next(cx)).await {
            let row = row?;
            let rev = int(&row, "rev")?;
            match row.try_get::<&str, _>("kind")? {
                "quiz" => quiz_key = quiz_key.max(Some(rev)),
                "timed" => timed_key = timed_key.max(Some(rev)),
                "written" => {
                    paper = paper.max(Some((rev, row.try_get::<Option<i32>, _>("review")?)))
                }
                _ => return Err(INVALID),
            }
        }
        drop(keys);
        let (exam_key, review_key) = paper.map_or((None, None), |(n, r)| (Some(n), r));
        let row = assessment_dao::evidence(db, quiz_key, timed_key, exam_key, review_key).await?;
        if row.try_get::<Option<i32>, _>("revision")?.is_some() {
            out.insert("quiz".to_owned(), quiz(&row)?);
        }
        if let Some(revision) = row.try_get::<Option<i32>, _>("timed_version")? {
            let score = Decimal::parse(row.try_get("timed_score")?)?;
            out.insert(
                "exam".to_owned(),
                Evidence::new(json!({"revision":revision}), Some(score)),
            );
        }
        if row.try_get::<Option<i32>, _>("review_revision")?.is_some() {
            out.insert("text_exam".to_owned(), written(&row)?);
        }
    }
    if !assignments.is_empty() {
        use super::super::attempt_history::{self, Scope};
        for r in attempt_history::load(db, Scope::Grade(&assignments)).await? {
            let state = optional(&r, "state")?;
            let score = if state.as_deref() == Some("released") {
                work_score(&r)?
            } else {
                None
            };
            out.insert(text(&r,"id")?,Evidence::new(json!({
 "attempt":text(&r,"attempt_id")?,"revision":r.try_get::<Option<i32>,_>("version")?,
 "assignment_version":int(&r,"assignment_version")?,"review_state":state
 }),score));
        }
    }
    Ok(out)
}
