use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn tests(db: &mut PgConnection) -> super::super::Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("protocol").cast_as("text"), "protocol")
            .expr_as(Expr::col("status").cast_as("text"), "status")
            .column("error_code")
            .expr_as(Expr::col("created_at").cast_as("text"), "created_at")
            .expr_as(Expr::col("finished_at").cast_as("text"), "finished_at")
            .from_as(("private", "oversight_tests"), "t")
            .order_by(("t", "protocol"), Order::Asc)
            .order_by(("t", "created_at"), Order::Desc),
    );
    super::super::super::ordered_rows::first(db, sqlx::query_with(sql, args)).await
}

pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns([
                "edition",
                "users",
                "roles",
                "gross",
                "admin",
                "management",
                "writable",
            ])
            .from(("private", "oversight_actor"))
            .and_where(Expr::col("mail")),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn academy(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col("id").cast_as("text"), "id")
            .column("email")
            .expr_as(Expr::col("created_at").cast_as("text"), "created_at")
            .column("delivery_rejected")
            .expr_as(Expr::col("status").cast_as("text"), "status")
            .columns([
                "unclaimed",
                "company_invitation",
                "delivery_course_bound",
                "current_course",
            ])
            .from_as(("private", "oversight_academy"), "i")
            .order_by(("i", "created_at"), Order::Desc)
            .order_by(("i", "id"), Order::Asc)
            .limit(80),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
