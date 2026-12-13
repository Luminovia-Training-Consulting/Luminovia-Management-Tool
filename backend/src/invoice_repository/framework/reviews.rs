//! Course review commands. All changes share the same serializable transaction
//! with their audit event. Updating a stale document is a version conflict.
use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Submit {
    p_course_run_id: String,
    p_lecturer_id: String,
    p_rating: i32,
    p_comment: String,
    #[serde(default)]
    p_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Delete {
    p_review_id: String,
    p_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Moderate {
    p_review_id: String,
    p_hidden: bool,
    p_reason: String,
}
pub(super) async fn list(db: &mut PgConnection) -> Result<Value> {
    let dates = bounded(
        sqlx::query_as::<_, (String, String)>(
            "select course_run_id::text,ends_at::text from private.review_dates limit $1",
        )
        .bind(LIMIT)
        .fetch_all(&mut *db)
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
    let courses=bounded(sqlx::query("select t.run_id::text,r.title,t.id::text as lecturer_id,t.display_name,v.id::text,v.rating::int,
        v.comment,v.version,v.hidden,v.moderation_reason,v.deleted_at is not null as deleted
        from private.review_teachers t join private.review_courses r on r.id=t.run_id
        left join private.review_mine v on v.course_run_id=t.run_id and v.lecturer_id=t.id
        where t.run_id=any($1::text[]::uuid[]) limit $2").bind(ends.keys().collect::<Vec<_>>()).bind(LIMIT).fetch_all(db).await?)?;
    let mut items = BTreeMap::new();
    for c in courses {
        let run: &str = c.try_get("run_id")?;
        let teacher: &str = c.try_get("lecturer_id")?;
        let label: &str = c.try_get("display_name")?;
        let review = if let Some(id) = c.try_get::<Option<&str>, _>("id")? {
            json!({"id":id,"rating":c.try_get::<i32,_>("rating")?,"comment":c.try_get::<&str,_>("comment")?,
                "version":c.try_get::<i32,_>("version")?,"hidden":c.try_get::<bool,_>("hidden")?,
                "moderation_reason":c.try_get::<Option<&str>,_>("moderation_reason")?,"deleted":c.try_get::<bool,_>("deleted")?})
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
    sqlx::query("insert into private.evaluation_audit(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)")
        .bind(event).bind(id).bind(details.to_string()).execute(db).await?;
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
    let last: String = sqlx::query_scalar(
        "select ends_at::text from private.review_dates where course_run_id=$1::text::uuid
        order by private.review_dates.ends_at desc limit 1",
    )
    .bind(&run)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if stamp(&last)? > now {
        return Err(DENIED);
    }
    sqlx::query("select id from private.review_teachers where run_id=$1::text::uuid and id=$2::text::uuid and staff")
        .bind(&run).bind(&teacher).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let query = if s.p_version == 0 {
        "insert into private.evaluation_own(reviewer_id,course_run_id,lecturer_id,rating,comment)
            values(auth.uid(),$1::text::uuid,$2::text::uuid,$3,$4) returning id::text"
    } else {
        "update private.evaluation_own set rating=$3,comment=$4,version=$5,deleted_at=null,updated_at=$6::text::timestamptz
            where course_run_id=$1::text::uuid and lecturer_id=$2::text::uuid and version=$7 returning id::text"
    };
    let mut stmt = sqlx::query_scalar::<_, String>(query)
        .bind(&run)
        .bind(&teacher)
        .bind(s.p_rating)
        .bind(comment);
    if s.p_version != 0 {
        stmt = stmt.bind(next).bind(utc(now)).bind(s.p_version)
    }
    let id = stmt
        .fetch_optional(&mut *db)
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
    let version:i32=sqlx::query_scalar("select version from private.evaluation_own where id=$1::text::uuid and deleted_at is null for update")
        .bind(&id).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if version != input.p_version {
        return Err(ReadError::Conflict);
    }
    let change = sqlx::query(
        "update private.evaluation_own set comment='',version=$2,deleted_at=$3::text::timestamptz,
        updated_at=$3::text::timestamptz where id=$1::text::uuid and version=$4",
    )
    .bind(&id)
    .bind(version.checked_add(1).ok_or(BAD)?)
    .bind(utc(Timestamp::now()))
    .bind(version)
    .execute(&mut *db)
    .await?;
    if change.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    audit(db, &id, "course.review.deleted", json!({})).await?;
    Ok(Value::Null)
}
pub(super) async fn moderate(db: &mut PgConnection, input: Moderate) -> Result<Value> {
    let id = input.p_review_id;
    parse_uuid_bytes(&id).map_err(|_| BAD)?;
    let reason = input.p_reason.trim_matches(' ');
    if !(1..=1000).contains(&reason.chars().count()) {
        return Err(BAD);
    }
    let version: i32 = sqlx::query_scalar(
        "select version from private.evaluation_moderate where id=$1::text::uuid for update",
    )
    .bind(&id)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let change = sqlx::query(
        "update private.evaluation_moderate set version=$2,hidden=$3,moderation_reason=$4,
        updated_at=$5::text::timestamptz where id=$1::text::uuid and version=$6",
    )
    .bind(&id)
    .bind(version.checked_add(1).ok_or(BAD)?)
    .bind(input.p_hidden)
    .bind(reason)
    .bind(utc(Timestamp::now()))
    .bind(version)
    .execute(&mut *db)
    .await?;
    if change.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    audit(
        db,
        &id,
        "course.review.moderated",
        json!({"hidden":input.p_hidden,"reason":reason}),
    )
    .await?;
    Ok(Value::Null)
}
