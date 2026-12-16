use super::Scope;
use crate::invoice_repository::builder::statement;
use futures_core::stream::BoxStream;
use sea_query::{Expr, Query};
use sqlx::{Error, PgConnection};
pub(super) fn sizes<'a>(
    db: &'a mut PgConnection,
    scope: &Scope,
) -> BoxStream<'a, Result<(i64, bool), Error>> {
    let mut q = Query::select();
    q.column("size_bytes");
    match scope {
        Scope::Academy => q
            .expr(Expr::Constant(false.into()))
            .from(("private", "academy_stored_sizes")),
        Scope::Reservation { .. } => q
            .column("owned")
            .from(("private", "reservation_stored_sizes")),
    };
    let (sql, args) = statement(&q);
    sqlx::query_as_with(sql, args).fetch(db)
}
