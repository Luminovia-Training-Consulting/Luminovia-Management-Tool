use super::exam::Paper;
use super::*;
use crate::invoice_repository::course_hooks::Milestone;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    p_run_id: String,
    p_action: String,
    #[serde(deserialize_with = "Option::deserialize")]
    p_revision: Option<i32>,
    p_expected: i32,
    p_payload: Value,
}
pub(super) async fn apply(db: &mut PgConnection, p: Change) -> Result<Value> {
    let action = p.p_action.as_str();
    let expected = p.p_expected;
    let v = &p.p_payload;
    check(
        v.is_object()
            && (0..=999999999).contains(&expected)
            && matches!(
                action,
                "save_exam"
                    | "publish"
                    | "save_answers"
                    | "submit"
                    | "save_review"
                    | "release"
                    | "import_reviews"
                    | "set_extra_time"
            ),
    )?;
    let learner = matches!(action, "save_answers" | "submit");
    let a = lock(db, &p.p_run_id, !learner).await?;
    let papers = exam::papers(db, a.staff).await?;
    let revision = if matches!(action, "save_exam" | "publish") {
        if !a.manager && !a.internal {
            return Err(DENIED);
        }
        check(p.p_revision.is_none())?;
        author(db, &a.run, &papers, action, expected, v).await?
    } else {
        let paper = papers
            .iter()
            .find(|e| Some(e.revision) == p.p_revision && e.published.is_some())
            .ok_or(DENIED)?;
        if learner {
            let revision = answers(db, &a.run, paper, action == "submit", expected, v).await?;
            return Ok(json!(revision));
        }
        if action == "set_extra_time" {
            if !a.manager {
                return Err(DENIED);
            }
            extra(db, &a.run, paper, &papers, expected, v).await?
        } else {
            grade::apply(db, &a, paper, action, expected, v).await?
        }
    };
    audit(db, &a.run, &format!("course.text_exam.{action}"), json!({})).await?;
    Ok(json!(revision))
}

async fn author(
    db: &mut PgConnection,
    run: &str,
    papers: &[Paper],
    action: &str,
    expected: i32,
    v: &Value,
) -> Result<i32> {
    let head = papers.first();
    if action == "publish" {
        keys(v, &[])?;
        let e = head.filter(|e| e.revision == expected).ok_or(CONFLICT)?;
        if e.published.is_some() {
            return Ok(expected);
        }
        check(e.closes > jiff::Timestamp::now())?;
        if e.overlaps(papers, e.closes) {
            return Err(CONFLICT);
        }
        let milestone = Milestone::TextExam.arm(db, true).await?;
        let now = jiff::Timestamp::now().to_string();
        sqlx::query("update private.assess_text_papers set published_at=$2::text::timestamptz where revision=$1 returning revision")
 .bind(expected).bind(now).fetch_optional(&mut *db).await?.ok_or(CONFLICT)?;
        milestone.finish(db, run).await?;
        return Ok(expected);
    }
    keys(
        v,
        &[
            "title",
            "opens_at",
            "closes_at",
            "pass_percent",
            "questions",
            "second_reviewer_required",
        ],
    )?;
    let title = trim(text(v, "title")?, 160)?;
    let opens = text(v, "opens_at")?.parse::<Timestamp>().map_err(|_| BAD)?;
    let closes = text(v, "closes_at")?
        .parse::<Timestamp>()
        .map_err(|_| BAD)?;
    check(
        (1..=7_i64 * 86400 * 1000000).contains(&(closes.as_microsecond() - opens.as_microsecond())),
    )?;
    let threshold = number(&v["pass_percent"], 1, 100)?;
    let second = match v.get("second_reviewer_required") {
        Some(value) => value.as_bool().ok_or(BAD)?,
        None => head.is_some_and(|e| e.second),
    };
    let questions = v["questions"].as_array().ok_or(BAD)?;
    check((1..=20).contains(&questions.len()))?;
    let mut clean = Vec::new();
    for q in questions {
        keys(q, &["prompt", "max_points"])?;
        clean.push(json!({"prompt":trim(text(q,"prompt")?,2000)?,"max_points":number(&q["max_points"],1,999)?}));
    }
    let clean = Value::Array(clean);
    let next = expected.checked_add(1).ok_or(INVALID)?;
    if let Some(e) = head
        && (expected..=next).contains(&e.revision)
        && e.title == title
        && e.opens == opens
        && e.closes == closes
        && e.threshold == threshold
        && e.questions == clean
        && e.second == second
    {
        return Ok(e.revision);
    }
    if head.map_or(0, |e| e.revision) != expected {
        return Err(CONFLICT);
    }
    sqlx::query("insert into private.assess_text_papers(run_id,revision,title,opens_at,closes_at,pass_percent,questions,second_reviewer_required)
 values($1::text::uuid,$2,$3,$4::text::timestamptz,$5::text::timestamptz,$6,$7::text::jsonb,$8)")
 .bind(run).bind(next).bind(title).bind(utc(opens)).bind(utc(closes)).bind(threshold).bind(clean.to_string()).bind(second).execute(db).await?;
    Ok(next)
}

async fn answers(
    db: &mut PgConnection,
    run: &str,
    e: &Paper,
    submit: bool,
    expected: i32,
    v: &Value,
) -> Result<i32> {
    keys(v, &["answers"])?;
    let values = v["answers"].as_array().ok_or(BAD)?;
    if e.questions.is_null() {
        return Err(CONFLICT);
    }
    check(values.len() == e.questions.as_array().ok_or(INVALID)?.len())?;
    for value in values {
        let answer = value.as_str().ok_or(BAD)?;
        check(
            answer.chars().count() <= 4000
                && !answer.contains('\0')
                && (!submit || !answer.trim().is_empty()),
        )?;
    }
    let prior:Option<(i32,String,bool)>=sqlx::query_as("select revision,answers::text,submitted_at is not null from private.assess_text_attempt where exam_revision=$1 for update")
 .bind(e.revision).fetch_optional(&mut *db).await?;
    let next = expected.checked_add(1).ok_or(INVALID)?;
    if let Some((revision, answers, done)) = &prior {
        if *revision == next && *done == submit && decode(answers)? == v["answers"] {
            return Ok(next);
        }
        if *done || *revision != expected {
            return Err(CONFLICT);
        }
    } else if expected != 0 {
        return Err(CONFLICT);
    }
    let at = jiff::Timestamp::now();
    if !(e.opens..e.personal).contains(&at) {
        return Err(CONFLICT);
    }
    let submitted = submit.then(|| utc(at));
    if prior.is_some() {
        sqlx::query("update private.assess_text_attempt set revision=$2,answers=$3::text::jsonb,submitted_at=$4::text::timestamptz
 where exam_revision=$1 and submitted_at is null returning revision")
 .bind(e.revision).bind(next).bind(v["answers"].to_string()).bind(submitted).fetch_optional(db).await?.ok_or(CONFLICT)?;
    } else {
        sqlx::query("insert into private.assess_text_attempt(run_id,exam_revision,learner_id,revision,answers,submitted_at)
 values($1::text::uuid,$2,auth.uid(),$3,$4::text::jsonb,$5::text::timestamptz)")
 .bind(run).bind(e.revision).bind(next).bind(v["answers"].to_string()).bind(submitted).execute(db).await?;
    }
    Ok(next)
}
pub(super) async fn subject(db: &mut PgConnection, target: &str, enrolled: bool) -> Result<bool> {
    let profile = sqlx::query(
        "select id from private.assess_text_subjects where id=$1::text::uuid for share",
    )
    .bind(target)
    .fetch_optional(&mut *db)
    .await?;
    if profile.is_none() {
        return Ok(false);
    }
    let role=sqlx::query("select user_id from private.assess_text_participant where user_id=$1::text::uuid for share").bind(target).fetch_optional(&mut *db).await?;
    let member = sqlx::query(
        "select user_id from private.assess_text_member where user_id=$1::text::uuid for share",
    )
    .bind(target)
    .fetch_optional(&mut *db)
    .await?;
    let course=sqlx::query("select user_id from private.assess_text_course where user_id=$1::text::uuid and (not $2 or status='enrolled') for share")
 .bind(target).bind(enrolled).fetch_optional(db).await?;
    Ok(role.is_some() && member.is_some() && course.is_some())
}
async fn extra(
    db: &mut PgConnection,
    run: &str,
    e: &Paper,
    papers: &[Paper],
    expected: i32,
    v: &Value,
) -> Result<i32> {
    keys(v, &["learner_id", "extra_minutes"])?;
    let target = id(text(v, "learner_id")?)?;
    let minutes = number(&v["extra_minutes"], 0, 480)?;
    if jiff::Timestamp::now() >= e.opens {
        return Err(CONFLICT);
    }
    if !subject(db, &target, true).await? {
        return Err(DENIED);
    }
    let prior:Option<(i32,i32)>=sqlx::query_as("select revision,extra_minutes::int from private.assessment_text_extra where exam_revision=$1 and learner_id=$2::text::uuid")
 .bind(e.revision).bind(&target).fetch_optional(&mut *db).await?;
    let next = expected.checked_add(1).ok_or(INVALID)?;
    if let Some((revision, old)) = prior
        && old == minutes
        && (expected..=next).contains(&revision)
    {
        return Ok(revision);
    }
    if prior.map_or(0, |x| x.0) != expected
        || e.overlaps(papers, deadline(e.closes, minutes)?)
        || jiff::Timestamp::now() >= e.opens
    {
        return Err(CONFLICT);
    }
    sqlx::query("insert into private.assess_text_time(run_id,exam_revision,learner_id,revision,extra_minutes)
 values($1::text::uuid,$2,$3::text::uuid,$4,$5)").bind(run).bind(e.revision).bind(target).bind(next).bind(minutes).execute(db).await?;
    Ok(next)
}
