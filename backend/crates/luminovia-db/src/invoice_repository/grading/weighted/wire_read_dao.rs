use super::{PgConnection, PgRow, Result};
use crate::invoice_repository::{
    builder::{statement, text},
    ordered_rows,
};
use sea_query::{Expr, ExprTrait, Query};

fn integer(column: &'static str) -> Expr {
    Expr::col(column).cast_as("int")
}

pub(super) async fn policy_version(db: &mut PgConnection) -> Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(integer("version"), "version")
            .from(("private", "grading_policy")),
    );
    ordered_rows::number(db, sqlx::query_with(sql, args)).await
}

pub(super) async fn policy(db: &mut PgConnection, version: i32) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(integer("version"), "version")
            .expr_as(integer("threshold"), "threshold")
            .column("missing_required")
            .column("separate_reviewer")
            .expr_as(text("items"), "items")
            .expr_as(text("categories"), "categories")
            .expr_as(text("created_at"), "created_at")
            .from(("private", "grading_policy"))
            .and_where(Expr::col("version").eq(version)),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn exemptions(db: &mut PgConnection, version: i32) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .column("item_key")
            .expr_as(integer("revision"), "revision")
            .column("excused")
            .column("reason")
            .from(("private", "grading_exemptions"))
            .and_where(Expr::col("policy_version").eq(version))
            .order_by("item_key", sea_query::Order::Asc)
            .order_by("revision", sea_query::Order::Desc),
    );
    ordered_rows::first(db, sqlx::query_with(sql, args)).await
}

pub(super) async fn review_revision(db: &mut PgConnection) -> Result<Option<i32>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(integer("revision"), "revision")
            .from(("private", "grading_reviews")),
    );
    ordered_rows::number(db, sqlx::query_with(sql, args)).await
}

pub(super) async fn review(db: &mut PgConnection, revision: i32) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(integer("revision"), "revision")
            .expr_as(integer("policy_version"), "policy_version")
            .expr_as(integer("prior_release"), "prior_release")
            .column("fingerprint")
            .expr_as(text("reviewed_at"), "reviewed_at")
            .column("own_review")
            .column("reason")
            .from(("private", "grading_reviews"))
            .and_where(Expr::col("revision").eq(revision)),
    );
    Ok(sqlx::query_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn latest(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(integer("revision"), "revision")
            .from(("private", "grading_releases")),
    );
    ordered_rows::latest(db, sqlx::query_with(sql, args), "revision").await
}

pub(super) async fn history(db: &mut PgConnection, before: Option<i32>) -> Result<Vec<PgRow>> {
    let mut query = Query::select();
    query
        .expr_as(integer("revision"), "revision")
        .expr_as(text("released_at"), "released_at")
        .expr_as(text("result"), "result")
        .column("reason")
        .from(("private", "grading_releases"))
        .order_by("revision", sea_query::Order::Desc)
        .limit(21);
    if let Some(revision) = before {
        query.and_where(Expr::col("revision").lt(revision));
    }
    let (sql, args) = statement(&query);
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
