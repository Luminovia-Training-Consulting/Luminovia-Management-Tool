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
async fn quiz(db: &mut PgConnection) -> Result<Option<Evidence>> {
    let row=sqlx::query("select g.source_score::int,g.grade_percent::text,g.grade_label,g.revision::int,g.attempt_id::text,g.quiz_version::int,p.scheme,p.bands::text
 from private.grading_subject s join private.grading_revisions g on g.user_id=s.user_id and s.assessor
 join private.grading_policies p on p.version=g.policy_version order by g.revision desc limit 1")
 .fetch_optional(db).await?;
    let Some(r) = row else { return Ok(None) };
    let source = int(&r, "source_score")?;
    let default = marks::mark(&text(&r, "scheme")?, &parse(&text(&r, "bands")?)?, source)?;
    let label = optional(&r, "grade_label")?;
    let original = default["grade_label"].as_str();
    let percent = optional(&r, "grade_percent")?;
    let unscored = percent.is_none() && label.as_deref() != original;
    let score = if let Some(token) = percent {
        Some(Decimal::parse(&token)?)
    } else if original.is_some() && !unscored {
        Some(Decimal::integer(i64::from(source))?)
    } else {
        None
    };
    Ok(Some(Evidence::new(
        json!({"revision":int(&r,"revision")?,"attempt":text(&r,"attempt_id")?,"quiz_version":int(&r,"quiz_version")?,"unscored":unscored}),
        score,
    )))
}
async fn timed(db: &mut PgConnection) -> Result<Option<Evidence>> {
    let r: Option<(i32, String)> =
        sqlx::query_as("select version::int,score::text from private.grading_timed")
            .fetch_optional(db)
            .await?;
    let Some((revision, score)) = r else {
        return Ok(None);
    };
    Ok(Some(Evidence::new(
        json!({"revision":revision}),
        Some(Decimal::parse(&score)?),
    )))
}
async fn written(db: &mut PgConnection) -> Result<Option<Evidence>> {
    // Only the most recent published exam is eligible, even if a previous
    // exam has a later review.
    let row=sqlx::query("select e.revision::int exam_revision,e.questions::text,r.revision::int,r.points::text
 from (select revision,questions from private.grading_exams order by revision desc limit 1) e
 join private.grading_scores r on r.exam_revision=e.revision join private.grading_subject s on s.user_id=r.learner_id
 order by r.revision desc limit 1").fetch_optional(db).await?;
    let Some(r) = row else { return Ok(None) };
    let num = exams::total(&parse(&text(&r, "points")?)?)?;
    let den = exams::maximum(&parse(&text(&r, "questions")?)?)?;
    let score = match (num, den) {
        (Some(n), Some(d)) if d > 0 => {
            Some(Decimal::integer(n)?.mul(100)?.div(Decimal::integer(d)?)?)
        }
        _ => None,
    };
    Ok(Some(Evidence::new(
        json!({"revision":int(&r,"revision")?,"exam_revision":int(&r,"exam_revision")?}),
        score,
    )))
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
    for key in keys {
        let found = match key.as_str() {
            "quiz" => quiz(db).await?,
            "exam" => timed(db).await?,
            "text_exam" => written(db).await?,
            _ => {
                assignments.push(key.clone());
                None
            }
        };
        if let Some(e) = found {
            out.insert(key.clone(), e);
        }
    }
    if !assignments.is_empty() {
        for r in sqlx::query("select id::text,attempt_id::text,assignment_version::int,team_rubric::text,rubric::text,version::int,state::text,scores::text from private.grading_work where id=any($1::text[]::uuid[])")
 .bind(&assignments).fetch_all(db).await?{
 let state=optional(&r,"state")?;
 let score=if state.as_deref()==Some("released"){work_score(&r)?}else{None};
 out.insert(text(&r,"id")?,Evidence::new(json!({
 "attempt":text(&r,"attempt_id")?,"revision":r.try_get::<Option<i32>,_>("version")?,
 "assignment_version":int(&r,"assignment_version")?,"review_state":state
 }),score));
 }
    }
    Ok(out)
}
