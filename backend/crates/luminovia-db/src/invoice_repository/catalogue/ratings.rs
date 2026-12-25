use super::*;
mod wire_read_dao;
use crate::invoice_repository::{framework::evaluation::dispatch_rating, period::bounded};
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ClassFeedbackInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Query {
    p_class_id: String,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_job_id: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_after: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
    p_job_id: String,
    p_class_id: String,
    p_score: i32,
    p_expected_version: i32,
    #[serde(default)]
    p_comment: String,
}
struct Assignment {
    claim: String,
    course: String,
    org: String,
}
async fn load(db: &mut PgConnection, class: &str, job: &str) -> Result<Assignment> {
    wire_read_dao::load(db, class, job).await?.ok_or(DENIED)
}
async fn complete(db: &mut PgConnection, claim: &str) -> Result<bool> {
    let last = wire_read_dao::last_slot(db, claim).await?;
    Ok(last.is_some_and(|t| t < Timestamp::now()))
}
pub(super) async fn read(db: &mut PgConnection, p: Query) -> Result<Value> {
    let class = id(&p.p_class_id)?;
    let after = p.p_after.as_deref().map(id).transpose()?;
    let (course, can_rate) = if let Some(job) = p.p_job_id {
        let a = load(db, &class, &id(&job)?).await?;
        (Some(a.course), complete(db, &a.claim).await?)
    } else {
        if !wire_read_dao::exists(db, wire_read_dao::scope(&class)).await? {
            return Err(DENIED);
        }
        (None, false)
    };
    let scores = bounded(
        crate::invoice_repository::projection_dao::class_ratings_for_class_id(&class)
            .row_all(&mut *db)
            .await?,
    )?;
    let mut sum = 0_i64;
    let mut count = 0_i64;
    let mut own_ids = Vec::new();
    let mut own_meta = Vec::new();
    for row in &scores {
        let score = row.try_get::<i32, _>("score")?;
        if flag(row, "mine")? && Some(text(row, "run_id")?) == course.as_deref() {
            let row_id = text(row, "id")?;
            own_ids.push(row_id);
            own_meta.push((score, row.try_get::<i32, _>("version")?));
        }
        if flag(row, "available_via_dispatch")? || flag(row, "premium")? {
            sum += i64::from(score);
            count += 1;
        }
    }
    let mut comments_by_id = wire_read_dao::own_comments(db, &own_ids).await?;
    let mut rating = Value::Null;
    for (row_id, (score, version)) in own_ids.into_iter().zip(own_meta) {
        let comment = comments_by_id.remove(row_id).ok_or(STALE)?;
        rating = json!({"score":score,"comment":comment,"version":version});
    }
    let avg = (count > 0).then(|| ((sum * 100 + count / 2) / count) as f64 / 100.0);
    let rows = operations_dao::ratings(db, &class, after.as_deref()).await?;
    let mut items = Vec::with_capacity(rows.len());
    for r in rows.iter().take(25) {
        let score = r.try_get::<Option<i32>, _>("score")?;
        items.push(json!({"id":text(r,"id")?,"score":score,"comment":text(r,"comment")?,"source":if score.is_some(){"lecturer"}else{"company"}}));
    }
    let next = if rows.len() > 25 {
        items.last().map(|x| &x["id"])
    } else {
        None
    };
    Ok(
        json!({"count":count,"average":avg,"comments":{"items":items,"next":next},"rating":rating,"can_rate":can_rate,"can_comment":course.is_none()}),
    )
}
pub(super) async fn rate(db: &mut PgConnection, p: Save) -> Result<Value> {
    let class = id(&p.p_class_id)?;
    let job = id(&p.p_job_id)?;
    let comment = p.p_comment.trim_matches([' ', '\t', '\n', '\r']);
    if !(1..=5).contains(&p.p_score)
        || p.p_expected_version < 0
        || comment.contains('\0')
        || comment.chars().count() > 2000
    {
        return Err(BAD);
    }
    let a = load(db, &class, &job).await?;
    for (kind, key) in [
        (wire_read_dao::VoteLock::Job, &job),
        (wire_read_dao::VoteLock::Course, &a.course),
        (wire_read_dao::VoteLock::Company, &a.org),
    ] {
        if !wire_read_dao::exists(db, wire_read_dao::vote_lock(kind, key)).await? {
            return Err(DENIED);
        }
    }
    actor(db, None, true, false).await?;
    crate::invoice_repository::row_dao::class_vote_claim(&a.claim)
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::class_vote_slots(&a.claim)
        .drain(&mut *db)
        .await?;
    crate::invoice_repository::context_dao::Lock::actor("", "")
        .acquire(&mut *db)
        .await?;
    if load(db, &class, &job).await?.claim != a.claim || !complete(db, &a.claim).await? {
        return Err(DENIED);
    }
    dispatch_rating(
        db,
        &a.course,
        &class,
        p.p_score,
        comment,
        p.p_expected_version,
    )
    .await
}
