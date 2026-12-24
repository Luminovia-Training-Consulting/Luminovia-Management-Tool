use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::postgres::PgRow;
pub(super) enum Scope {
    Items { all: bool },
    Sessions,
}
fn timestamp(raw: String) -> Expr {
    Expr::val(raw).cast_as("text").cast_as("timestamptz")
}
pub(super) async fn period(
    db: &mut PgConnection,
    scope: Scope,
    start: String,
    end: String,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    for field in ["id", "claim_id", "job_id", "starts_at", "ends_at"] {
        q.expr_as(text(field), field);
    }
    q.columns(["title", "time_zone"]);
    let (table, direction) = match scope {
        Scope::Items { all } => {
            for field in [
                "session_id",
                "lecturer_id",
                "reviewed_by",
                "reviewed_at",
                "created_at",
                "updated_at",
            ] {
                q.expr_as(text(field), field);
            }
            q.columns([
                "break_minutes",
                "note",
                "state",
                "version",
                "review_note",
                "lecturer_name",
            ]);
            if !all {
                q.and_where(Expr::col("own"));
            }
            ("staff_time_items", Order::Desc)
        }
        Scope::Sessions => {
            q.column("invoiced");
            ("staff_time_sessions", Order::Asc)
        }
    };
    let (s, a) = statement(
        q.from_as(("private", table), "t")
            .and_where(Expr::col("starts_at").lt(timestamp(end)))
            .and_where(Expr::col("ends_at").gt(timestamp(start)))
            .order_by(("t", "starts_at"), direction)
            .order_by(("t", "id"), Order::Asc)
            .limit(501),
    );
    Ok(sqlx::query_with(s, a).fetch_all(db).await?)
}
