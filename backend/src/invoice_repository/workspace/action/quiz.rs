use super::*;
use crate::invoice_repository::assessments::{
    arm_quiz_draft_cleanup, clear_superseded_quiz_drafts, layout,
};
pub(super) async fn configure(db: &mut PgConnection, c: &Change<'_>) -> Result<()> {
    require(c.has("staff"))?;
    let p = c.data;
    let questions = p["questions"].as_array().ok_or(BAD)?;
    let published = p["published"].as_bool().ok_or(BAD)?;
    let threshold = integer(&p["pass_percent"])?;
    let attempts = integer(&p["max_attempts"])?;
    if !(1..=layout::MAX_QUESTIONS).contains(&questions.len())
        || !(50..=100).contains(&threshold)
        || !(1..=10).contains(&attempts)
    {
        return Err(BAD);
    }
    for q in questions {
        line(&q["prompt"], 1, 500)?;
        let choices = q["options"].as_array().ok_or(BAD)?;
        let correct = usize::try_from(integer(&q["correct"])?).map_err(|_| BAD)?;
        if !(2..=6).contains(&choices.len()) || correct >= choices.len() {
            return Err(BAD);
        }
        for opt in choices {
            if !(1..=300).contains(&string(opt)?.chars().count()) {
                return Err(BAD);
            }
        }
    }
    sqlx::query("insert into private.ws_edit_quiz(run_id) select $1::text::uuid where not exists(select from private.ws_edit_quiz)").bind(c.run).execute(&mut *db).await?;
    let next = sqlx::query_scalar::<_, i32>(
        "update private.ws_edit_quiz set version=$2 where version=$1 returning version",
    )
    .bind(c.expected)
    .bind(next_version(c.expected)?)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(STALE)?;
    let notice = published.then_some(Notice::Quiz(next));
    if let Some(notice) = notice {
        notice.arm(db, c.run).await?;
    }
    arm_quiz_draft_cleanup(db, c.run, next, None).await?;
    sqlx::query("insert into private.ws_edit_versions(run_id,version,questions,pass_percent,max_attempts,published) values($1::text::uuid,$2,$3::text::jsonb,$4,$5,$6)").bind(c.run).bind(next).bind(p["questions"].to_string()).bind(threshold).bind(attempts).bind(published).execute(&mut *db).await?;
    clear_superseded_quiz_drafts(db).await?;
    if let Some(notice) = notice {
        notice.emit(db, c.run).await?;
    }
    Ok(())
}
pub(super) async fn submit(db: &mut PgConnection, c: &Change<'_>) -> Result<Value> {
    require(c.has("learner"))?;
    let now =
        time(&one(db, "select to_jsonb(d)::text from private.ws_details d").await?["snapshot"])?;
    if c.scope["starts_at"].is_null() || time(&c.scope["starts_at"])? > now {
        return Err(BAD);
    }
    let request = key(&c.data["request_id"])?;
    let answers = &c.data["answers"];
    serial(db, format!("quiz-attempt:{}:{}", c.run, c.actor)).await?;
    if let Some(row) = sqlx::query_scalar::<_, String>(
        "select to_jsonb(a)::text from private.ws_edit_attempt a where request_id=$1::text::uuid",
    )
    .bind(&request)
    .fetch_optional(&mut *db)
    .await?
    {
        let old = decode(row)?;
        if old["answers"] != *answers || old["quiz_version"] != c.expected {
            return Err(BAD);
        }
        return Ok(fields(&old, "id score passed"));
    }
    let q = super::super::detail::quiz_state(db).await?;
    if !flag(&q, "published")
        || integer(&q["version"])? != c.expected
        || integer(&q["attempts"])? >= integer(&q["max_attempts"])?
    {
        return Err(BAD);
    }
    let list = decode(
        sqlx::query_scalar("select questions::text from private.ws_scoring")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?,
    )?;
    let questions = if q["draw_count"].is_null() {
        list.as_array().ok_or(INVALID)?.iter().collect::<Vec<_>>()
    } else {
        let (draw, positions) = sqlx::query_as::<_, (String, Vec<i32>)>(
            "select request_id::text,positions::int[] from private.ws_draw",
        )
        .fetch_optional(&mut *db)
        .await?
        .ok_or(STALE)?;
        if draw != request {
            return Err(STALE);
        }
        let questions = list.as_array().ok_or(INVALID)?;
        layout::selection(&positions, integer(&q["draw_count"])?, questions.len())?
            .into_iter()
            .map(|i| &questions[i])
            .collect::<Vec<_>>()
    };
    let items = answers.as_array().ok_or(BAD)?;
    if items.is_empty() || items.len() != questions.len() {
        return Err(BAD);
    }
    let mut correct = 0;
    for (a, q) in items.iter().zip(questions) {
        let idx = a.as_u64().ok_or(BAD)?;
        if idx >= q["options"].as_array().ok_or(INVALID)?.len() as u64 {
            return Err(BAD);
        }
        if integer(a)? == integer(&q["correct"])? {
            correct += 1;
        }
    }
    let score = 100 * correct / i32::try_from(items.len()).map_err(|_| INVALID)?;
    let passed = score >= integer(&q["pass_percent"])?;
    arm_quiz_draft_cleanup(db, c.run, c.expected, Some(&request)).await?;
    let target=sqlx::query_scalar::<_,String>("insert into private.ws_edit_attempt(run_id,quiz_version,user_id,request_id,answers,score,passed) values($1::text::uuid,$2,auth.uid(),$3::text::uuid,$4::text::jsonb,$5,$6) returning id::text").bind(c.run).bind(c.expected).bind(request).bind(answers.to_string()).bind(score).bind(passed).fetch_one(&mut *db).await?;
    sqlx::query("delete from private.learning_effect_accepted_quiz_draft")
        .execute(db)
        .await?;
    Ok(json!({"id":target,"score":score,"passed":passed}))
}
