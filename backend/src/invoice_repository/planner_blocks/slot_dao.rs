use crate::invoice_repository::{
    MAX_PAYMENTS, ReadError,
    builder::{statement, text, uuid, uuid_set},
    period,
};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn slots(
    db: &mut PgConnection,
    keys: &[String],
    detail: bool,
    visit: impl FnMut(PgRow) -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    let mut q = Query::select();
    q.expr(text("job_id"))
        .expr(text("starts_at"))
        .expr(text("ends_at"))
        .from(("private", "block_slots"))
        .and_where(uuid_set("job_id", keys))
        .limit(MAX_PAYMENTS as u64 + 1);
    if detail {
        q.order_by("starts_at", Order::Asc)
            .order_by("id", Order::Asc);
    }
    let (sql, args) = statement(&q);
    period::visit_limited(db, sqlx::query_with(sql, args), visit).await
}

pub(super) async fn first(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<jiff::Timestamp>, ReadError> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("starts_at"))
            .from(("private", "block_slots"))
            .and_where(Expr::col("job_id").eq(uuid(key))),
    );
    period::first_session_start(db, sqlx::query_with(sql, args)).await
}
