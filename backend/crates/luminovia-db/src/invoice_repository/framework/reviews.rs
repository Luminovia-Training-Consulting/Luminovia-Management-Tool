//! Course review commands. All changes share the same serializable transaction
//! with their audit event. Updating a stale document is a version conflict.
use super::*;
mod wire_read_dao;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SubmitCourseReviewInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Submit {
    p_course_run_id: String,
    p_lecturer_id: String,
    p_rating: i32,
    p_comment: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i32>", optional))]
    p_version: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "DeleteCourseReviewInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Delete {
    p_review_id: String,
    p_version: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ModerateCourseReviewInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Moderate {
    p_review_id: String,
    p_hidden: bool,
    p_reason: String,
}
pub(super) async fn list(db: &mut PgConnection) -> Result<Value> {
    let dates = bounded(
        crate::invoice_repository::projection_dao::review_dates_bounded()
            .record_all::<(String, String)>(&mut *db)
            .await?,
    )?;
    let now = Timestamp::now();
    let mut ends = BTreeMap::<String, Timestamp>::new();
    for (run, end) in dates {
        let at = stamp(&end)?;
        let last = ends.entry(run).or_insert(at);
        *last = (*last).max(at);
    }
    ends.retain(|_, end| *end <= now);
    if ends.is_empty() {
        return Ok(json!([]));
    }
    let courses = bounded(
        wire_read_dao::courses(db, ends.keys().map(String::as_str).collect(), LIMIT as u64).await?,
    )?;
    let mut items = BTreeMap::new();
    for c in courses {
        let run: &str = c.try_get("run_id")?;
        let teacher: &str = c.try_get("lecturer_id")?;
        let label: &str = c.try_get("display_name")?;
        let review = if let Some(id) = c.try_get::<Option<&str>, _>("id")? {
            json!({"id":id,"rating":c.try_get::<i32,_>("rating")?,"comment":c.try_get::<&str,_>("comment")?,
                "version":c.try_get::<i32,_>("version")?,"hidden":false,
                "moderation_reason":"","deleted":c.try_get::<bool,_>("deleted")?})
        } else {
            Value::Null
        };
        let end = ends.get(run).copied().ok_or(ReadError::Invalid)?;
        items.insert(
            (
                std::cmp::Reverse(end),
                label.to_owned(),
                run.to_owned(),
                teacher.to_owned(),
            ),
            json!({"course_run_id":run,"title":c.try_get::<&str,_>("title")?,"lecturer_id":teacher,
            "lecturer_name":label,"ends_at":utc(end),"review":review}),
        );
    }
    Ok(Value::Array(items.into_values().collect()))
}
async fn audit(db: &mut PgConnection, id: &str, event: &str, details: Value) -> Result<()> {
    crate::invoice_repository::journal_dao::EVALUATION_AUDIT
        .record(db, event, id, &details)
        .await?;
    Ok(())
}
pub(super) async fn submit(db: &mut PgConnection, s: Submit) -> Result<Value> {
    let run = s.p_course_run_id.to_ascii_lowercase();
    let teacher = s.p_lecturer_id.to_ascii_lowercase();
    for id in [&run, &teacher] {
        parse_uuid_bytes(id).map_err(|_| BAD)?;
    }
    if !(1..=5).contains(&s.p_rating) || s.p_version < 0 || s.p_comment.chars().count() > 2000 {
        return Err(BAD);
    }
    let comment = s.p_comment.trim_matches(' ');
    let next = s.p_version.checked_add(1).ok_or(BAD)?;
    let now = Timestamp::now();
    let last = wire_read_dao::last_end(db, &run).await?;
    if last.ok_or(DENIED)? > now {
        return Err(DENIED);
    }
    if !wire_read_dao::teacher(&mut *db, &run, &teacher).await? {
        return Err(DENIED);
    }
    let id = wire_read_dao::save(
        &mut *db,
        wire_read_dao::SaveReviewArgs {
            run: &run,
            teacher: &teacher,
            rating: s.p_rating,
            comment,
            version: s.p_version,
            next,
            now: utc(now),
        },
    )
    .await?
    .ok_or(ReadError::Conflict)?;
    audit(
        db,
        &id,
        "course.review.saved",
        json!({"course_run_id":run,"lecturer_id":teacher,"version":next}),
    )
    .await?;
    Ok(Value::String(id))
}
pub(super) async fn delete(db: &mut PgConnection, input: Delete) -> Result<Value> {
    let id = input.p_review_id;
    parse_uuid_bytes(&id).map_err(|_| BAD)?;
    let version = wire_read_dao::locked_version(&mut *db, &id)
        .await?
        .ok_or(DENIED)?;
    if version != input.p_version {
        return Err(ReadError::Conflict);
    }
    let change = crate::invoice_repository::mutation_dao::update_evaluation_own(
        &mut *db,
        &id,
        version.checked_add(1).ok_or(BAD)?,
        utc(Timestamp::now()),
        version,
    )
    .await?;
    if change.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    audit(db, &id, "course.review.deleted", json!({})).await?;
    Ok(Value::Null)
}
pub(super) async fn moderate(db: &mut PgConnection, input: Moderate) -> Result<Value> {
    if input.p_hidden {
        return Err(DENIED);
    }
    let id = input.p_review_id;
    parse_uuid_bytes(&id).map_err(|_| BAD)?;
    let reason = input.p_reason.trim_matches(' ');
    if !(1..=1000).contains(&reason.chars().count()) {
        return Err(BAD);
    }
    let version: i32 = crate::invoice_repository::projection_dao::evaluation_moderate_for_id(&id)
        .scalar_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let change = crate::invoice_repository::mutation_dao::update_evaluation_moderate(
        &mut *db,
        &id,
        version.checked_add(1).ok_or(BAD)?,
        false,
        reason,
        utc(Timestamp::now()),
        version,
    )
    .await?;
    if change.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    audit(
        db,
        &id,
        "course.review.moderated",
        json!({"hidden":false,"reason":reason}),
    )
    .await?;
    Ok(Value::Null)
}
