use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn slots(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("starts_at").cast_as("text"))
            .expr(Expr::col("ends_at").cast_as("text"))
            .expr(Expr::col("config").cast_as("text"))
            .from(("private", "copy_slots"))
            .order_by_expr(Expr::col("starts_at").cast_as("timestamptz"), Order::Asc)
            .order_by("id", Order::Asc)
            .limit(61),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn tasks(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns(["label", "client_visible"])
            .from(("private", "copy_tasks"))
            .order_by("id", Order::Asc)
            .limit(super::super::LIMIT as u64),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn request(
    db: &mut PgConnection,
    request: Option<&str>,
    destination: &str,
    command: String,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "copy_write_requests"))
            .columns(["actor_id", "request_id", "target_run_id", "command"])
            .values_panic([
                Func::cust("auth.uid").into(),
                Expr::val(request.map(str::to_owned))
                    .cast_as("text")
                    .cast_as("uuid"),
                uuid(destination),
                Expr::val(command).cast_as("text").cast_as("jsonb"),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
