use super::Scope;
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};
use sqlx::{Error, PgConnection};

pub(super) fn aggregate_query(scope: &Scope) -> SelectStatement {
    let mut q = Query::select();
    let total = Expr::from(Func::coalesce([
        Expr::from(Func::sum(Expr::col("size_bytes"))),
        Expr::val(0),
    ]))
    .cast_as("bigint");
    let has_negative = Expr::from(Func::coalesce([
        Expr::from(Func::min(Expr::col("size_bytes"))),
        Expr::val(0_i64),
    ]))
    .lt(0_i64);
    match scope {
        Scope::Academy => {
            q.expr_as(total, "total_bytes")
                .expr_as(Expr::val(0_i64).cast_as("bigint"), "owned_bytes")
                .expr_as(has_negative, "has_negative")
                .from(("private", "academy_stored_sizes"));
        }
        Scope::Reservation { .. } => {
            let owned = Expr::from(Func::coalesce([
                Expr::from(Func::sum(
                    Expr::case(Expr::col("owned"), Expr::col("size_bytes")).finally(0),
                )),
                Expr::val(0),
            ]))
            .cast_as("bigint");
            q.expr_as(total, "total_bytes")
                .expr_as(owned, "owned_bytes")
                .expr_as(has_negative, "has_negative")
                .from(("private", "reservation_stored_sizes"));
        }
    }
    q
}

pub(super) async fn totals(
    db: &mut PgConnection,
    scope: &Scope,
) -> Result<(i64, i64, bool), Error> {
    let q = aggregate_query(scope);
    let (sql, args) = statement(&q);
    sqlx::query_as_with(sql, args).fetch_one(db).await
}
