//! Typed persistence for course scheduling facts.
use super::super::{
    LIMIT, ReadError, bounded,
    readiness::dao::{BundleRow, bundle_select, push_bounded},
};
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Expr, ExprTrait, Query, SelectStatement, UnionType};
use sqlx::PgConnection;

pub(in crate::invoice_repository::training) type SlotRow = (String, String, String, String);
pub(in crate::invoice_repository::training) struct AllocationRow {
    pub(in crate::invoice_repository::training) run: String,
    pub(in crate::invoice_repository::training) id: String,
    pub(in crate::invoice_repository::training) teacher: String,
    pub(in crate::invoice_repository::training) job: String,
    pub(in crate::invoice_repository::training) start: String,
    pub(in crate::invoice_repository::training) end: String,
    pub(in crate::invoice_repository::training) eligible: bool,
    pub(in crate::invoice_repository::training) claim: Option<String>,
}

pub(in crate::invoice_repository::training) fn schedule_arms(
    ids: &[String],
) -> [SelectStatement; 2] {
    [
        bundle_select(
            ("slot", "ts", "training_slots", "run_id"),
            ids,
            [
                Some(text("id")),
                Some(text("starts_at")),
                Some(text("ends_at")),
                None,
                None,
                None,
                None,
                None,
                None,
            ],
            [None, None, None, None, None],
            [None, None],
        ),
        bundle_select(
            ("allocation", "ta", "training_allocations", "run_id"),
            ids,
            [
                Some(text("id")),
                Some(text("lecturer_id")),
                Some(text("job_id")),
                Some(text("starts_at")),
                Some(text("ends_at")),
                Some(text("claim_id")),
                None,
                None,
                None,
            ],
            [Some(Expr::col("teacher")), None, None, None, None],
            [None, None],
        ),
    ]
}

pub(in crate::invoice_repository::training) fn push_schedule_row(
    row: BundleRow,
    slots: &mut Vec<SlotRow>,
    allocations: &mut Vec<AllocationRow>,
) -> Result<bool, ReadError> {
    match row.kind.as_str() {
        "slot" => push_bounded(
            slots,
            (
                row.run_id.ok_or(ReadError::Invalid)?,
                row.t1.ok_or(ReadError::Invalid)?,
                row.t2.ok_or(ReadError::Invalid)?,
                row.t3.ok_or(ReadError::Invalid)?,
            ),
        )?,
        "allocation" => push_bounded(
            allocations,
            AllocationRow {
                run: row.run_id.ok_or(ReadError::Invalid)?,
                id: row.t1.ok_or(ReadError::Invalid)?,
                teacher: row.t2.ok_or(ReadError::Invalid)?,
                job: row.t3.ok_or(ReadError::Invalid)?,
                start: row.t4.ok_or(ReadError::Invalid)?,
                end: row.t5.ok_or(ReadError::Invalid)?,
                claim: row.t6,
                eligible: row.b1.ok_or(ReadError::Invalid)?,
            },
        )?,
        _ => return Ok(false),
    }
    Ok(true)
}

pub(super) async fn schedules(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<(Vec<SlotRow>, Vec<AllocationRow>), ReadError> {
    if ids.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let [mut query, allocations_arm] = schedule_arms(ids);
    query.union(UnionType::All, allocations_arm);
    let (sql, args) = statement(&query);
    let mut slots = Vec::new();
    let mut allocations = Vec::new();
    let mut rows = sqlx::query_as_with::<_, BundleRow, _>(sql, args).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        if !push_schedule_row(row?, &mut slots, &mut allocations)? {
            return Err(ReadError::Invalid);
        }
    }
    Ok((slots, allocations))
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
