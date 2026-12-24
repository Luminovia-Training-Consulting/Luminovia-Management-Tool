use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn courses(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("course_run_id"))
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", "replan_courses"))
            .order_by(("replan_courses", "starts_at"), Order::Asc)
            .order_by(("replan_courses", "id"), Order::Asc)
            .limit(61),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn offers(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("job_id"))
            .expr(text("course_session_id"))
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", "replan_offers"))
            .order_by(("replan_offers", "id"), Order::Asc)
            .limit(50001),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn active_slots(
    db: &mut PgConnection,
    claim: &str,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", "replan_slots"))
            .and_where(Expr::col("claim_id").eq(uuid(claim)))
            .and_where(Expr::col("released_at").is_null())
            .order_by("id", Order::Asc)
            .limit(61),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn release_slots(
    db: &mut PgConnection,
    released_at: String,
    ids: &[String],
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "replan_slots"))
            .value(
                "released_at",
                Expr::val(released_at)
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(uuid_set("id", ids))
            .and_where(Expr::col("released_at").is_null()),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
