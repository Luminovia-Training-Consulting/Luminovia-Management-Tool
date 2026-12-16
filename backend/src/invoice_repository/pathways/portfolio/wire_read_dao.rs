use super::super::{PgConnection, PgRow, Result};
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Order, Query, extension::postgres::PgFunc};

pub(super) async fn teacher(db: &mut PgConnection, course: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("run")
            .from(("private", "paths_teachers"))
            .and_where(Expr::col("run").eq(uuid(course)))
            .and_where(Expr::col("teacher").eq(Func::cust("auth.uid"))),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn shares(db: &mut PgConnection, ids: &[String]) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("s", "id")).cast_as("text"))
            .expr(Expr::col(("s", "entry_id")).cast_as("text"))
            .expr(Expr::col(("s", "revision")).cast_as("int"))
            .expr(Expr::col(("s", "shared_at")).cast_as("text"))
            .expr(Expr::col(("s", "revoked_at")).cast_as("text"))
            .columns([("s", "title"), ("s", "display_name")])
            .from_as(("private", "paths_shares"), "s")
            .and_where(Expr::col(("s", "entry_id")).eq(PgFunc::any(
                Expr::val(ids.to_vec()).cast_as("text[]").cast_as("uuid[]"),
            )))
            .order_by(("s", "shared_at"), Order::Desc)
            .order_by(("s", "id"), Order::Asc),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn targets(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("l", "run")).cast_as("text"), "run")
            .column(("l", "title"))
            .expr_as(Expr::col(("t", "teacher")).cast_as("text"), "teacher")
            .column(("t", "display_name"))
            .from_as(("private", "paths_learners"), "l")
            .join_as(
                JoinType::InnerJoin,
                ("private", "paths_teachers"),
                "t",
                Expr::col(("l", "run")).equals(("t", "run")),
            )
            .and_where(Expr::col(("l", "learner")).eq(Func::cust("auth.uid")))
            .and_where(Expr::col(("t", "teacher")).ne(Func::cust("auth.uid")))
            .order_by(("l", "title"), Order::Asc)
            .order_by(("t", "display_name"), Order::Asc)
            .order_by(("l", "run"), Order::Asc),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
