//! Bound projections and mutations for training block review.
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn offers(
    db: &mut PgConnection,
    keys: &[String],
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("job_id"))
            .columns(["code", "department", "status", "provisional"])
            .from(("private", "block_offers"))
            .and_where(uuid_set("job_id", keys)),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn detail(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("job_id"))
            .columns([
                "version",
                "status",
                "title",
                "code",
                "department",
                "description",
                "terms",
                "provisional",
            ])
            .expr(text("total_amount"))
            .columns([
                "currency",
                "rate_unit",
                "response",
                "delivery_type",
                "location",
            ])
            .from(("private", "block_jobs"))
            .and_where(Expr::col("job_id").eq(uuid(key))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn responses(
    db: &mut PgConnection,
    key: &str,
) -> Result<Vec<PgRow>, crate::invoice_repository::ReadError> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("lecturer_id"))
            .columns(["name", "response"])
            .from(("private", "block_answers"))
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .order_by("changed_at", Order::Asc)
            .order_by("lecturer_id", Order::Asc)
            .limit(50001),
    );
    crate::invoice_repository::period::bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn authorize(db: &mut PgConnection, key: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "block_edit_imports"))
            .value("authorized_publication", true)
            .and_where(Expr::col("job_id").eq(uuid(key))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn review(
    db: &mut PgConnection,
    key: &str,
    reviewed: &str,
    provisional: bool,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "block_edit_imports"))
            .value(
                "reviewed",
                Expr::val(reviewed.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb"),
            )
            .value("provisional", provisional)
            .and_where(Expr::col("job_id").eq(uuid(key))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn version(
    db: &mut PgConnection,
    key: &str,
    next: i32,
    prior: i32,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "block_edit_imports"))
            .value("version", next)
            .and_where(Expr::col("job_id").eq(uuid(key)))
            .and_where(Expr::col("version").eq(prior)),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
