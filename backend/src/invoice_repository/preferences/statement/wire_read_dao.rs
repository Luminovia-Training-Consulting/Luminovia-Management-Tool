//! Typed projections for statement reservations, payments and time entries.
use crate::invoice_repository::{
    ReadError,
    builder::{statement, text, uuid_set},
    period::bounded,
};
use sea_query::{Condition, Expr, ExprTrait, Func, Query, SelectStatement};
use sqlx::{PgConnection, Row, postgres::PgRow};

type Result<T> = std::result::Result<T, ReadError>;

async fn rows(db: &mut PgConnection, query: &SelectStatement) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(query);
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn reservations(
    db: &mut PgConnection,
    keys: &[String],
    limit: u64,
) -> Result<Vec<String>> {
    let mut query = Query::select();
    query
        .expr_as(text("claim_id"), "claim_id")
        .from(("private", "statement_reservations"))
        .and_where(uuid_set("claim_id", keys))
        .limit(limit);
    let (sql, args) = statement(&query);
    bounded(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn payments(
    db: &mut PgConnection,
    keys: &[String],
    limit: u64,
) -> Result<Vec<(Option<String>, Option<String>)>> {
    let mut query = Query::select();
    query
        .expr_as(text("invoice_id"), "invoice_id")
        .expr_as(text("amount"), "amount")
        .from(("private", "statement_payments"))
        .and_where(uuid_set("invoice_id", keys))
        .limit(limit);
    rows(db, &query)
        .await?
        .into_iter()
        .map(|r| Ok((r.try_get(0)?, r.try_get(1)?)))
        .collect()
}

pub(super) struct TimeEntry {
    pub(super) claim: Option<String>,
    pub(super) start: Option<String>,
    pub(super) end: Option<String>,
    pub(super) breaks: Option<i64>,
}

pub(super) async fn minutes(
    db: &mut PgConnection,
    keys: &[String],
    all: bool,
    limit: u64,
) -> Result<Vec<TimeEntry>> {
    rows(db, &minutes_query(keys, all, limit))
        .await?
        .into_iter()
        .map(|r| {
            Ok(TimeEntry {
                claim: r.try_get(0)?,
                start: r.try_get(1)?,
                end: r.try_get(2)?,
                breaks: r.try_get(3)?,
            })
        })
        .collect()
}

fn minutes_query(keys: &[String], all: bool, limit: u64) -> SelectStatement {
    let mut query = Query::select();
    query
        .expr_as(text("claim_id"), "claim_id")
        .expr_as(text("starts_at"), "starts_at")
        .expr_as(text("ends_at"), "ends_at")
        .expr_as(
            Expr::col("break_minutes").cast_as("bigint"),
            "break_minutes",
        )
        .from(("private", "statement_time"))
        .and_where(uuid_set("claim_id", keys))
        .cond_where(
            Condition::any()
                .add(Expr::val(all))
                .add(Expr::col("lecturer_id").eq(Func::cust("auth.uid"))),
        )
        .limit(limit);
    query
}

pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let mut query = Query::select();
    query
        .columns(["finance", "time_zone", "display_name"])
        .from(("private", "analytics_actor"));
    let (sql, args) = statement(&query);
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn invoices(
    db: &mut PgConnection,
    keys: &[String],
    by_claim: bool,
    limit: u64,
) -> Result<Vec<PgRow>> {
    rows(db, &invoices_query(keys, by_claim, limit)).await
}

fn invoices_query(keys: &[String], by_claim: bool, limit: u64) -> SelectStatement {
    let mut query = Query::select();
    for column in ["id", "claim_id"] {
        query.expr(text(column));
    }
    query.column("number").expr(text("status"));
    for column in [
        "total_amount",
        "due_on",
        "series_approval_id",
        "exception_approval_id",
        "kind",
        "gross_amount",
        "base_amount",
    ] {
        query.expr(text(column));
    }
    query
        .column("amended")
        .column("interim")
        .expr(text("created_at"))
        .from(("private", "statement_invoices"))
        .and_where(uuid_set(if by_claim { "claim_id" } else { "id" }, keys))
        .limit(limit);
    query
}

fn scope(all: bool) -> Condition {
    Condition::any()
        .add(Expr::val(all))
        .add(Expr::col("lecturer_id").eq(Func::cust("auth.uid")))
}

pub(super) async fn sessions(
    db: &mut PgConnection,
    from: String,
    until: String,
    all: bool,
    limit: u64,
) -> Result<Vec<PgRow>> {
    let at = |s: String| Expr::val(s).cast_as("text").cast_as("timestamptz");
    let selected = Query::select()
        .column(("x", "claim_id"))
        .from_as(("private", "earning_session_inputs"), "x")
        .join_as(
            sea_query::JoinType::InnerJoin,
            ("private", "earning_base"),
            "c",
            Expr::col(("c", "claim_id")).equals(("x", "claim_id")),
        )
        .and_where(Expr::col(("x", "superseded")).is_null())
        .and_where(Expr::col(("x", "starts_at")).gte(at(from)))
        .and_where(Expr::col(("x", "starts_at")).lt(at(until)))
        .and_where(Expr::val(all).or(Expr::col(("c", "lecturer_id")).eq(Func::cust("auth.uid"))))
        .take();
    rows(
        db,
        Query::select()
            .expr(text("claim_id"))
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", "earning_session_inputs"))
            .and_where(Expr::col("superseded").is_null())
            .and_where(Expr::col("claim_id").in_subquery(selected))
            .limit(limit),
    )
    .await
}

fn revisions(ids: &[String], all: bool) -> SelectStatement {
    Query::select()
        .expr(text("claim_id"))
        .column("version")
        .from(("private", "earning_versions"))
        .and_where(uuid_set("claim_id", ids))
        .cond_where(scope(all))
        .limit(super::LIMIT as u64)
        .take()
}

pub(super) async fn versions(
    db: &mut PgConnection,
    ids: &[String],
    all: bool,
) -> Result<crate::invoice_repository::amendments::Versions> {
    use sqlx::IntoArguments;
    let (sql, args) = statement(&revisions(ids, all));
    crate::invoice_repository::amendments::reduce(
        db,
        sqlx::query_with(sql, args.into_arguments()),
        ids.len(),
    )
    .await
}

fn terms(ids: Vec<String>, versions: Vec<Option<i32>>, all: bool) -> SelectStatement {
    // Preserve absent revisions without relying on nullable SQLx array elements.
    let numbers = versions
        .into_iter()
        .map(|n| n.map(|v| v.to_string()).unwrap_or_default())
        .collect::<Vec<_>>();
    let paired = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]")),
            "k",
        )
        .expr_as(
            Func::cust("unnest").arg(Expr::val(numbers).cast_as("text[]")),
            "v",
        )
        .take();
    let picked = Query::select()
        .column("k")
        .expr_as(
            Expr::from(Func::cust("nullif").arg(Expr::col("v")).arg("")).cast_as("integer"),
            "rev",
        )
        .from_subquery(paired, "pairs")
        .take();
    Query::select()
        .expr(text("claim_id"))
        .expr(text("lecturer_id"))
        .columns(["lecturer_name", "title", "customer_name"])
        .expr(text("status"))
        .expr(text("amount"))
        .expr(text("rate_unit"))
        .expr(text("total_amount"))
        .columns([
            "currency",
            "revised_amount",
            "revised_unit",
            "revised_total",
        ])
        .expr(text("created_at"))
        .from_as(("private", "earning_base"), "c")
        .join_subquery(
            sea_query::JoinType::InnerJoin,
            picked,
            "picked",
            Expr::col(("c", "claim_id")).equals(("picked", "k")),
        )
        .join_as(
            sea_query::JoinType::LeftJoin,
            ("private", "earning_terms"),
            "m",
            Expr::col(("c", "claim_id"))
                .equals(("m", "amended_claim"))
                .and(Expr::col(("m", "version")).equals(("picked", "rev"))),
        )
        .and_where(
            Expr::col(("picked", "rev"))
                .is_null()
                .or(Expr::col(("m", "version")).is_not_null()),
        )
        .cond_where(scope(all))
        .limit(1001)
        .take()
}

pub(super) async fn claims(
    db: &mut PgConnection,
    heads: crate::invoice_repository::amendments::Versions,
    all: bool,
) -> Result<Vec<PgRow>> {
    let (ids, versions) = heads.into_iter().unzip();
    rows(db, &terms(ids, versions, all)).await
}
pub(in crate::invoice_repository) fn signatures() -> [String; 2] {
    [
        statement(&revisions(&[], false)).0.0,
        statement(&terms(vec![], vec![], false)).0.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actor_scope_is_bound() {
        let query = minutes_query(&["untrusted-value".to_owned()], false, 10);
        let (sql, _) = statement(&query);
        assert!(sql.0.contains("$1"));
        assert!(sql.0.contains("$2"));
        assert!(!sql.0.contains("untrusted-value"));
        assert!(sql.0.contains("auth.uid()"));
        assert!(!sql.0.contains("\"auth.uid\""));
    }
}
