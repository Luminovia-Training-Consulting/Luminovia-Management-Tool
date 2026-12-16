//! Typed persistence for course scheduling facts.
use super::super::{LIMIT, ReadError, bounded};
use sqlx::PgConnection;

pub(super) type SlotRow = (String, String, String, String);
pub(super) struct AllocationRow {
    pub(super) run: String,
    pub(super) id: String,
    pub(super) teacher: String,
    pub(super) job: String,
    pub(super) start: String,
    pub(super) end: String,
    pub(super) eligible: bool,
    pub(super) claim: Option<String>,
}

pub(super) async fn slots(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<SlotRow>, ReadError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    bounded(
        sqlx::query_as(
            "select run_id::text,id::text,starts_at::text,ends_at::text from private.training_slots
         where run_id=any($1::text[]::uuid[]) limit $2",
        )
        .bind(ids)
        .bind(LIMIT)
        .fetch_all(db)
        .await?,
    )
}

pub(super) async fn allocations(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<AllocationRow>, ReadError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = bounded(sqlx::query_as::<_, (String,String,String,String,String,String,bool,Option<String>)>(
        "select run_id::text,id::text,lecturer_id::text,job_id::text,starts_at::text,ends_at::text,teacher,
                claim_id::text
         from private.training_allocations where run_id=any($1::text[]::uuid[]) limit $2",
    )
    .bind(ids)
    .bind(LIMIT)
    .fetch_all(db)
    .await?)?;
    Ok(rows
        .into_iter()
        .map(
            |(run, id, teacher, job, start, end, eligible, claim)| AllocationRow {
                run,
                id,
                teacher,
                job,
                start,
                end,
                eligible,
                claim,
            },
        )
        .collect())
}

type Run = (String, String, Option<String>, Option<String>);
type Position = (String, String, Option<String>, String, String, i64, bool);
pub(super) async fn runs(
    db: &mut PgConnection,
    ctx: &super::Context,
) -> Result<Vec<Run>, ReadError> {
    bounded(
        sqlx::query_as(READ_RUNS)
            .bind(ctx.begin.to_string())
            .bind(ctx.end.to_string())
            .bind(LIMIT)
            .fetch_all(db)
            .await?,
    )
}
pub(super) async fn topics(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<(String, String, String, String)>, ReadError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    bounded(
        sqlx::query_as(READ_TOPICS)
            .bind(ids)
            .bind(LIMIT)
            .fetch_all(db)
            .await?,
    )
}
pub(super) async fn positions(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<Position>, ReadError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    bounded(
        sqlx::query_as(READ_POSITIONS)
            .bind(ids)
            .bind(LIMIT)
            .fetch_all(db)
            .await?,
    )
}
const READ_RUNS:&str="select r.id::text,r.title,r.organisation_id::text,r.name from private.training_runs r where exists(
 select from private.training_slots s where s.run_id=r.id and s.starts_at<$2::text::timestamptz and s.ends_at>$1::text::timestamptz) limit $3";
const READ_TOPICS: &str = "select run_id::text,id::text,label_de,label_en from private.training_topics where run_id=any($1::text[]::uuid[]) limit $2";
const READ_POSITIONS:&str="select run_id::text,id::text,course_session_id::text,starts_at::text,ends_at::text,capacity::bigint,cover
 from private.training_positions where run_id=any($1::text[]::uuid[]) limit $2";
