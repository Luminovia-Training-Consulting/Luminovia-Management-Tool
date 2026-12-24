use super::{LIMIT, PgConnection};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};

pub(super) async fn rejected(
    db: &mut PgConnection,
    id: &str,
) -> Result<Vec<(String, String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("lecturer_id"), "lecturer_id")
            .column("display_name")
            .expr_as(text("id"), "id")
            .from(("private", "roster_claims"))
            .and_where(Expr::col("job_id").eq(uuid(id)))
            .and_where(Expr::col("decision").eq(Expr::Constant("rejected".into())))
            .and_where(Expr::col("rejection_released_at").is_null())
            .order_by("decided_at", Order::Desc)
            .order_by("id", Order::Asc)
            .limit(LIMIT as u64),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn confirmed(
    db: &mut PgConnection,
    id: &str,
) -> Result<Vec<sqlx::postgres::PgRow>, sqlx::Error> {
    let c = |column: &'static str| Expr::col(("c", column));
    let (sql, args) = statement(
        Query::select()
            .expr_as(c("id").cast_as("text"), "id")
            .expr_as(c("lecturer_id").cast_as("text"), "lecturer_id")
            .column(("c", "display_name"))
            .expr_as(c("created_at").cast_as("text"), "created_at")
            .column(("c", "decision"))
            .from_as(("private", "roster_claims"), "c")
            .and_where(c("job_id").eq(uuid(id)))
            .and_where(c("status").eq(Expr::Constant("confirmed".into())))
            .order_by(("c", "created_at"), Order::Asc)
            .order_by(("c", "id"), Order::Asc)
            .limit(LIMIT as u64),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
