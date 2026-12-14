use super::*;
use crate::invoice_repository::{
    framework::evaluation::dispatch_rating,
    period::{bounded, stamp},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Query {
    p_class_id: String,
    p_job_id: Option<String>,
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
    let (claim,course,org)=sqlx::query_as("select id::text,course_id::text,organisation_id::text from private.class_claims where job_id=$1::text::uuid and class_id=$2::text::uuid")
 .bind(job).bind(class).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(Assignment { claim, course, org })
}
async fn complete(db: &mut PgConnection, claim: &str) -> Result<bool> {
    let last:Option<String>=sqlx::query_scalar("select s.ends_at::text from private.class_slots s where s.claim_id=$1::text::uuid order by s.ends_at desc limit 1")
 .bind(claim).fetch_optional(db).await?;
    Ok(last
        .as_deref()
        .map(stamp)
        .transpose()?
        .is_some_and(|t| t < Timestamp::now()))
}
pub(super) async fn read(db: &mut PgConnection, p: Query) -> Result<Value> {
    let class = id(&p.p_class_id)?;
    let after = p.p_after.as_deref().map(id).transpose()?;
    let (course, can_rate) = if let Some(job) = p.p_job_id {
        let a = load(db, &class, &id(&job)?).await?;
        (Some(a.course), complete(db, &a.claim).await?)
    } else {
        sqlx::query("select id from private.class_scope where id=$1::text::uuid and company")
            .bind(&class)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        (None, false)
    };
    let scores=bounded(sqlx::query("select id::text,run_id::text,mine,score::int,version,available_via_dispatch,premium from private.class_ratings where class_id=$1::text::uuid limit 50001").bind(&class).fetch_all(&mut *db).await?)?;
    let mut sum = 0_i64;
    let mut count = 0_i64;
    let mut rating = Value::Null;
    for row in &scores {
        let score = row.try_get::<i32, _>("score")?;
        if flag(row, "mine")? && Some(text(row, "run_id")?) == course.as_deref() {
            let comment: String = sqlx::query_scalar(
                "select comment from private.class_ratings where id=$1::text::uuid and mine",
            )
            .bind(text(row, "id")?)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(STALE)?;
            rating =
                json!({"score":score,"comment":comment,"version":row.try_get::<i32,_>("version")?});
        }
        if flag(row, "available_via_dispatch")? || flag(row, "premium")? {
            sum += i64::from(score);
            count += 1;
        }
    }
    let avg = (count > 0).then(|| ((sum * 100 + count / 2) / count) as f64 / 100.0);
    let rows=sqlx::query("select id::text,comment,score from (
 select id,comment,score::int from private.class_ratings where class_id=$1::text::uuid and (available_via_dispatch or premium)
 union all select id,comment,null::int from private.class_comments where class_id=$1::text::uuid
 ) entries where $2::text is null or entries.id>$2::text::uuid order by entries.id limit 26").bind(class).bind(after).fetch_all(db).await?;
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
    for (sql, key) in [
        (
            "select id from private.class_vote_job where id=$1::text::uuid for share",
            &job,
        ),
        (
            "select id from private.class_vote_course where id=$1::text::uuid for update",
            &a.course,
        ),
        (
            "select id from private.class_vote_company where id=$1::text::uuid for share",
            &a.org,
        ),
    ] {
        sqlx::query(sql)
            .bind(key)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    actor(db, None, true, false).await?;
    sqlx::query("select id from private.class_vote_claim where id=$1::text::uuid for share")
        .bind(&a.claim)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select id from private.class_vote_slots where claim_id=$1::text::uuid order by id for share").bind(&a.claim).fetch_all(&mut *db).await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended(auth.uid()::text,0))")
        .execute(&mut *db)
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
