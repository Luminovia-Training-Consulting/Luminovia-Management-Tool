//! Typed persistence for course scheduling facts.
use super::super::{LIMIT, ReadError, bounded};
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Expr, ExprTrait, Query};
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
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("run_id"), "run_id")
            .expr_as(text("id"), "id")
            .expr_as(text("starts_at"), "starts_at")
            .expr_as(text("ends_at"), "ends_at")
            .from(("private", "training_slots"))
            .and_where(uuid_set("run_id", ids))
            .limit(LIMIT as u64),
    );
    bounded(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn allocations(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<AllocationRow>, ReadError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("run_id"), "run_id")
            .expr_as(text("id"), "id")
            .expr_as(text("lecturer_id"), "lecturer_id")
            .expr_as(text("job_id"), "job_id")
            .expr_as(text("starts_at"), "starts_at")
            .expr_as(text("ends_at"), "ends_at")
            .column("teacher")
            .expr_as(text("claim_id"), "claim_id")
            .from(("private", "training_allocations"))
            .and_where(uuid_set("run_id", ids))
            .limit(LIMIT as u64),
    );
    let rows = bounded(
        sqlx::query_as_with::<
            _,
            (
                String,
                String,
                String,
                String,
                String,
                String,
                bool,
                Option<String>,
            ),
            _,
        >(sql, args)
        .fetch_all(db)
        .await?,
    )?;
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
    let overlaps = Query::select()
        .column(("s", "run_id"))
        .from_as(("private", "training_slots"), "s")
        .and_where(Expr::col(("s", "run_id")).equals(("r", "id")))
        .and_where(
            Expr::col(("s", "starts_at")).lt(Expr::val(ctx.end.to_string())
                .cast_as("text")
                .cast_as("timestamptz")),
        )
        .and_where(
            Expr::col(("s", "ends_at")).gt(Expr::val(ctx.begin.to_string())
                .cast_as("text")
                .cast_as("timestamptz")),
        )
        .to_owned();
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("title")
            .expr_as(text("organisation_id"), "organisation_id")
            .column("name")
            .from_as(("private", "training_runs"), "r")
            .and_where(Expr::exists(overlaps))
            .limit(LIMIT as u64),
    );
    bounded(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn topics(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<(String, String, String, String)>, ReadError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("run_id"), "run_id")
            .expr_as(text("id"), "id")
            .column("label_de")
            .column("label_en")
            .from(("private", "training_topics"))
            .and_where(uuid_set("run_id", ids))
            .limit(LIMIT as u64),
    );
    bounded(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn positions(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<Position>, ReadError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("run_id"), "run_id")
            .expr_as(text("id"), "id")
            .expr_as(text("course_session_id"), "course_session_id")
            .expr_as(text("starts_at"), "starts_at")
            .expr_as(text("ends_at"), "ends_at")
            .expr_as(Expr::col("capacity").cast_as("bigint"), "capacity")
            .column("cover")
            .from(("private", "training_positions"))
            .and_where(uuid_set("run_id", ids))
            .limit(LIMIT as u64),
    );
    bounded(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
