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

use crate::invoice_repository::amendments;
use sea_query::{Func, SelectStatement};
use std::sync::LazyLock;
fn heads(ids: &[String]) -> SelectStatement {
    Query::select()
        .expr(text("id"))
        .column("version")
        .from(("private", "reconcile_versions"))
        .and_where(uuid_set("id", ids))
        .limit(LIMIT as u64)
        .take()
}
pub(super) async fn versions(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<amendments::Versions, ReadError> {
    let (sql, args) = statement(&heads(ids));
    amendments::reduce(db, sqlx::query_with(sql, args), ids.len()).await
}
fn prices_query(ids: &[String]) -> SelectStatement {
    Query::select()
        .exprs(["id", "created_at", "amendment_id"].map(text))
        .from(("private", "reconcile_prices"))
        .and_where(uuid_set("id", ids))
        .limit(LIMIT as u64)
        .take()
}
pub(super) async fn prices(db: &mut PgConnection, ids: &[String]) -> Result<Vec<PgRow>, ReadError> {
    let (sql, args) = statement(&prices_query(ids));
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}
fn claims_query(
    ids: Vec<String>,
    versions: Vec<Option<i32>>,
    prices: Vec<Option<String>>,
) -> SelectStatement {
    // Keep the three arrays positional even when a claim lacks one amendment.
    // Decode the optional values after unnesting, before joining either history.
    let raw = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(ids).cast_as("text[]").cast_as("uuid[]")),
            "claim_key",
        )
        .expr_as(
            Func::cust("unnest").arg(
                Expr::val(
                    versions
                        .into_iter()
                        .map(|n| n.map(|v| v.to_string()).unwrap_or_default())
                        .collect::<Vec<_>>(),
                )
                .cast_as("text[]"),
            ),
            "number",
        )
        .expr_as(
            Func::cust("unnest").arg(
                Expr::val(
                    prices
                        .into_iter()
                        .map(Option::unwrap_or_default)
                        .collect::<Vec<_>>(),
                )
                .cast_as("text[]"),
            ),
            "price",
        )
        .take();
    let picked = Query::select()
        .column("claim_key")
        .expr_as(
            Expr::from(Func::cust("nullif").arg(Expr::col("number")).arg("")).cast_as("integer"),
            "revision_number",
        )
        .expr_as(
            Expr::from(Func::cust("nullif").arg(Expr::col("price")).arg("")).cast_as("uuid"),
            "price_id",
        )
        .from_subquery(raw, "wire")
        .take();
    let base = |col: &'static str| Expr::col(("c", col)).cast_as("text");
    Query::select()
        .column(("c", "currency"))
        .expr_as(base("status"), "status")
        .expr_as(base("total_amount"), "total_amount")
        .column(("m", "revised"))
        .expr_as(base("gross_total_amount"), "gross_total_amount")
        .expr_as(
            Expr::col(("p", "gross_total_amount")).cast_as("text"),
            "revised_gross",
        )
        .expr_as(base("compensation"), "compensation")
        .column(("c", "gross"))
        .expr_as(base("id"), "id")
        .expr_as(base("job_id"), "job_id")
        .columns([
            ("c", "title"),
            ("c", "customer_name"),
            ("c", "display_name"),
        ])
        .from_as(("private", "reconcile_base"), "c")
        .join_subquery(
            JoinType::InnerJoin,
            picked,
            "k",
            Expr::col(("c", "id")).equals(("k", "claim_key")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "reconcile_terms"),
            "m",
            Expr::col(("c", "id"))
                .equals(("m", "id"))
                .and(Expr::col(("m", "version")).equals(("k", "revision_number"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "reconcile_gross"),
            "p",
            Expr::col(("c", "id"))
                .equals(("p", "id"))
                .and(Expr::col(("p", "amendment_id")).equals(("k", "price_id"))),
        )
        .and_where(
            Expr::col(("k", "revision_number"))
                .is_null()
                .or(Expr::col(("m", "id")).is_not_null()),
        )
        .and_where(
            Expr::col(("k", "price_id"))
                .is_null()
                .or(Expr::col(("p", "id")).is_not_null()),
        )
        .order_by(("c", "title"), Order::Asc)
        .order_by(("c", "id"), Order::Asc)
        .limit(LIMIT as u64)
        .take()
}
pub(super) async fn claims(
    db: &mut PgConnection,
    ids: Vec<String>,
    versions: Vec<Option<i32>>,
    prices: Vec<Option<String>>,
) -> Result<Vec<PgRow>, ReadError> {
    let (sql, args) = statement(&claims_query(ids, versions, prices));
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}
pub(in crate::invoice_repository) fn signatures(view: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 3]> = LazyLock::new(|| {
        [
            heads(&[]),
            prices_query(&[]),
            claims_query(vec![], vec![], vec![]),
        ]
        .map(|q| statement(&q).0.0)
    });
    static LIST: LazyLock<[&str; 6]> = LazyLock::new(|| {
        [
            super::VERSIONS,
            &SQL[0],
            super::PRICES,
            &SQL[1],
            super::CLAIMS,
            &SQL[2],
        ]
    });
    match view {
        "reconcile_versions" => &LIST[..2],
        "reconcile_prices" => &LIST[2..4],
        "reconcile_terms" | "reconcile_gross" => &LIST[4..],
        _ => &[],
    }
}
