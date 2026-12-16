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
