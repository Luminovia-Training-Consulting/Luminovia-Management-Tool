use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

fn contains(column: &'static str, term: &str) -> Expr {
    Expr::from(
        Func::cust("pg_catalog.strpos")
            .arg(Func::lower(Expr::col(column)))
            .arg(term),
    )
    .gt(Expr::Constant(0_i32.into()))
}

pub(super) async fn candidates(
    db: &mut PgConnection,
    term: &str,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("display_name")
            .expr_as(text("luminovia_user_id"), "reference")
            .from(("private", "paths_candidates"))
            .and_where(contains("display_name", term).or(contains("luminovia_user_id", term)))
            .order_by("display_name", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(100),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn manager(db: &mut PgConnection, org: &str) -> Result<bool, sqlx::Error> {
    let sub = Query::select()
        .expr(Expr::Constant(1_i32.into()))
        .from(("private", "paths_orgs"))
        .and_where(Expr::col("id").eq(uuid(org)))
        .and_where(Expr::col("manager"))
        .to_owned();
    let (sql, args) = statement(Query::select().expr(Expr::exists(sub)));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

pub(super) async fn programs(
    db: &mut PgConnection,
    org: Option<String>,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut query = Query::select();
    query
        .expr_as(text("id"), "id")
        .columns(["title", "name"])
        .expr_as(Expr::col("archived_at").is_not_null(), "archived")
        .from(("private", "paths_programs"));
    if let Some(org) = org {
        query.and_where(Expr::col("organisation_id").eq(uuid(&org)));
    }
    query
        .order_by("archived", Order::Asc)
        .order_by("title", Order::Asc)
        .order_by("id", Order::Asc)
        .limit(100);
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn organisations(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("name")
            .from(("private", "paths_orgs"))
            .and_where(Expr::col("manager"))
            .order_by("name", Order::Asc)
            .order_by("id", Order::Asc)
            .limit(100),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn members(db: &mut PgConnection, term: &str) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("user_id"), "user_id")
            .columns(["display_name", "active"])
            .expr_as(text("status"), "status")
            .expr_as(text("class_id"), "class_id")
            .expr_as(Expr::col("version").cast_as("int"), "version")
            .from(("private", "paths_members"))
            .and_where(contains("display_name", term))
            .order_by("display_name", Order::Asc)
            .order_by("user_id", Order::Asc)
            .limit(100),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

// Bound by the first 100 titles, retaining every run tied with the last one.
// This keeps the final start-time tiebreaker independent of storage order.
pub(super) async fn courses(
    db: &mut PgConnection,
    company: Option<&str>,
    term: &str,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let Some(org) = company else {
        return Ok(vec![]);
    };
    let scope = Expr::col("organisation_id")
        .eq(uuid(org))
        .and(contains("title", term));
    let titles = Query::select()
        .column("title")
        .from(("private", "paths_runs_v2"))
        .and_where(scope.clone())
        .order_by("title", Order::Asc)
        .limit(100)
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("title")
            .from_as(("private", "paths_runs_v2"), "page")
            .and_where(scope)
            .and_where(Expr::col("title").in_subquery(titles))
            .order_by("title", Order::Asc)
            .order_by(("page", "id"), Order::Asc)
            .limit(crate::invoice_repository::MAX_PAYMENTS as u64 + 1),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

fn start_query(ids: &[&str]) -> sea_query::SelectStatement {
    Query::select()
        .expr_as(text("run_id"), "claim_id")
        .expr_as(text("starts_at"), "starts_at")
        .from(("private", "paths_run_sessions"))
        .and_where(crate::invoice_repository::builder::uuid_set("run_id", ids))
        .take()
}
pub(super) async fn starts(
    db: &mut PgConnection,
    ids: &[&str],
) -> super::super::Result<std::collections::HashMap<String, jiff::Timestamp>> {
    if ids.is_empty() {
        return Ok(Default::default());
    }
    let (sql, args) = statement(&start_query(ids));
    crate::invoice_repository::period::claim_starts(db, sqlx::query_with(sql, args)).await
}
pub(in crate::invoice_repository) fn start_signatures() -> &'static [&'static str] {
    use std::sync::LazyLock;
    static SQL: LazyLock<String> =
        LazyLock::new(|| start_query(&[]).build(sea_query::PostgresQueryBuilder).0);
    static SIGNATURES: LazyLock<[&str; 1]> = LazyLock::new(|| [&SQL]);
    &*SIGNATURES
}
#[cfg(test)]
mod signature_tests {
    #[test]
    fn path_session_reader_matches_runtime() {
        let (sql, _) = super::statement(&super::start_query(&["course-probe", "other-probe"]));
        assert!(
            crate::invoice_repository::amendments::revision_statements("paths_run_sessions")
                .contains(&sql.0.as_str())
        );
        assert!(!sql.0.contains("course-probe"));
    }
}
