use super::{Entry, LIMIT, PgConnection, PgRow, ReadError, bounded};
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query, UnionType};
pub(super) enum Projection {
    Times,
    Deliveries,
    Expenses,
    Bills,
    Items,
    Payments,
    Customer,
    Keys,
    Movement(Entry),
}
pub(super) async fn rows(
    db: &mut PgConnection,
    projection: Projection,
    ids: &[String],
) -> Result<Vec<PgRow>, ReadError> {
    use Projection::*;
    let mut q = Query::select();
    match projection {
        Times => {
            q.exprs(["starts_at", "ends_at"].map(text))
                .expr_as(
                    Expr::col("break_minutes").cast_as("bigint"),
                    "break_minutes",
                )
                .exprs(["state", "claim_id"].map(text))
                .from(("private", "reconcile_time"))
                .and_where(uuid_set("claim_id", ids));
        }
        Deliveries => {
            q.exprs(["actual_start", "actual_end", "claim_id"].map(text))
                .from(("private", "reconcile_delivery"))
                .and_where(uuid_set("claim_id", ids));
        }
        Expenses => {
            q.column("currency")
                .exprs(["approved_amount", "state", "claim_id"].map(text))
                .from(("private", "reconcile_expenses"))
                .and_where(uuid_set("claim_id", ids));
        }
        Bills | Items => {
            q.exprs(["id", "claim_id"].map(text))
                .from_as(("private", "reconcile_bills"), "b");
            if matches!(projection, Bills) {
                q.column("number")
                    .expr(text("status"))
                    .column("currency")
                    .and_where(uuid_set("claim_id", ids))
                    .order_by(("b", "created_at"), Order::Desc)
                    .order_by(("b", "id"), Order::Asc);
            } else {
                q.and_where(uuid_set("id", ids));
            }
            q.expr_as(text("total_amount"), "total")
                .expr_as(text("base_amount"), "base")
                .column("amended")
                .exprs(["exception_approval_id", "series_approval_id"].map(text));
        }
        Payments => {
            q.exprs(["invoice_id", "amount"].map(text))
                .from(("private", "reconcile_payments"))
                .and_where(uuid_set("invoice_id", ids));
        }
        Customer => {
            q.exprs(["claim_id", "id"].map(|f| Expr::col(("item", f)).cast_as("text")))
                .column(("item", "number"))
                .expr(Expr::col(("item", "total_amount")).cast_as("text"))
                .from_as(("private", "reconcile_customer"), "item")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "reconcile_base"),
                    "c",
                    Expr::col(("c", "id"))
                        .equals(("item", "claim_id"))
                        .and(Expr::col(("c", "currency")).equals(("item", "currency"))),
                )
                .and_where(Expr::col(("item", "claim_id")).eq(
                    sea_query::extension::postgres::PgFunc::any(
                        Expr::val(ids.to_vec()).cast_as("text[]").cast_as("uuid[]"),
                    ),
                ));
        }
        Keys => {
            q.exprs(["id", "claim_id"].map(text))
                .from(("private", "reconcile_customer"))
                .and_where(uuid_set("id", ids));
        }
        Movement(kind) => {
            let table = match kind {
                Entry::Credit => "settlement_credits",
                Entry::Payment => "settlement_payments",
                Entry::Refund => "settlement_refunds",
            };
            q.exprs(["invoice_id", "amount", "reverses_id"].map(text))
                .from(("private", table))
                .and_where(uuid_set("invoice_id", ids));
        }
    }
    let (sql, args) = statement(q.limit(LIMIT as u64));
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn zone(db: &mut PgConnection) -> sqlx::Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .column("time_zone")
            .from(("private", "analytics_actor"))
            .and_where(Expr::col("finance")),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
pub(super) async fn selected(
    db: &mut PgConnection,
    start: String,
    end: String,
) -> sqlx::Result<Vec<String>> {
    let time = |v: String| Expr::val(v).cast_as("text").cast_as("timestamptz");
    let (start, end) = (time(start), time(end));
    let slots = Query::select()
        .column("claim_id")
        .from_as(("private", "reconcile_slots"), "s")
        .and_where(Expr::col(("s", "claim_id")).equals(("c", "id")))
        .take();
    let empty = Query::select()
        .expr(text("id"))
        .from_as(("private", "reconcile_base"), "c")
        .and_where(Expr::col("created_at").gte(start.clone()))
        .and_where(Expr::col("created_at").lt(end.clone()))
        .and_where(Expr::not_exists(slots))
        .take();
    let (sql, args) = statement(
        Query::select()
            .distinct()
            .expr(text("claim_id"))
            .from(("private", "reconcile_slots"))
            .and_where(Expr::col("starts_at").lt(end))
            .and_where(Expr::col("ends_at").gt(start))
            .union(UnionType::All, empty)
            .limit(1001),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}
