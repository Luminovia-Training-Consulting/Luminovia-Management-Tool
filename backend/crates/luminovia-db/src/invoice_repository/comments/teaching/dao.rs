//! Only read the next page of session facts in the authorized teaching scope.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) const PAGE_SIZE: usize = 16;
pub(super) async fn candidates(
    db: &mut PgConnection,
    after: Option<&str>,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut q = Query::select();
    for field in ["slot_id", "lecturer_id", "starts_at", "ends_at"] {
        q.expr_as(text(field), field);
    }
    q.column("time_zone")
        .from_as(("private", "comment_teaching_candidates"), "x");
    if let Some(after) = after {
        q.and_where(Expr::col(("x", "slot_id")).gt(uuid(after)));
    }
    let (sql, args) = statement(
        q.order_by(("x", "slot_id"), Order::Asc)
            .limit(PAGE_SIZE as u64),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
