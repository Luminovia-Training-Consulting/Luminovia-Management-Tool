use super::{Entry, PgRow, ReadError, bounded, reconciliation::LIMIT};
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query, UnionType};
use sqlx::PgConnection;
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
/// Build the three bound arrays together. A missing amendment occupies the
/// same slot as its claim, so later terms and prices cannot shift to another id.
#[derive(Default)]
pub(super) struct Selection {
    ids: Vec<String>,
    revisions: Vec<String>,
    prices: Vec<String>,
}

impl Selection {
    pub(super) fn with_capacity(size: usize) -> Self {
        Self {
            ids: Vec::with_capacity(size),
            revisions: Vec::with_capacity(size),
            prices: Vec::with_capacity(size),
        }
    }

    pub(super) fn push(&mut self, id: String, version: Option<i32>, price: Option<String>) {
        self.ids.push(id);
        self.revisions
            .push(version.map(|n| n.to_string()).unwrap_or_default());
        self.prices.push(price.unwrap_or_default());
    }
}

fn claims_query(selected: Selection) -> SelectStatement {
    let raw = Query::select()
        .expr_as(
            Func::cust("unnest").arg(Expr::val(selected.ids).cast_as("text[]").cast_as("uuid[]")),
            "claim_key",
        )
        .expr_as(
            Func::cust("unnest").arg(Expr::val(selected.revisions).cast_as("text[]")),
            "number",
        )
        .expr_as(
            Func::cust("unnest").arg(Expr::val(selected.prices).cast_as("text[]")),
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
    selected: Selection,
) -> Result<Vec<PgRow>, ReadError> {
    let (sql, args) = statement(&claims_query(selected));
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

// The installer keeps historical compatibility pins separately. Only the
// builders used above may supply current reader signatures.
pub(in crate::invoice_repository) fn signatures(view: &str) -> &'static [&'static str] {
    static SQL: LazyLock<[String; 3]> = LazyLock::new(|| {
        [
            heads(&[]),
            prices_query(&[]),
            claims_query(Selection::default()),
        ]
        .map(|q| statement(&q).0.0)
    });
    static LIST: LazyLock<[&str; 3]> = LazyLock::new(|| SQL.each_ref().map(String::as_str));
    match view {
        "reconcile_versions" => &LIST[..1],
        "reconcile_prices" => &LIST[1..2],
        "reconcile_terms" | "reconcile_gross" => &LIST[2..],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_signatures_match_bound_reconciliation_queries() {
        let ids = [
            "d766c460-21b8-4fb9-805e-74603ea897ad".to_owned(),
            "a33fc7ef-77a3-4f96-8e17-edf42132aebb".to_owned(),
        ];
        let price = "123e4567-e89b-12d3-a456-426614174000";
        let mut selected = Selection::with_capacity(ids.len());
        selected.push(ids[0].clone(), None, Some(price.into()));
        selected.push(ids[1].clone(), Some(77), None);
        assert_eq!(selected.ids, ids);
        assert_eq!(selected.revisions, ["", "77"]);
        assert_eq!(selected.prices, [price, ""]);
        let (versions, _) = statement(&heads(&ids));
        let (prices, _) = statement(&prices_query(&ids));
        let (claims, _) = statement(&claims_query(selected));
        assert_eq!(signatures("reconcile_versions"), [versions.0.as_str()]);
        assert_eq!(signatures("reconcile_prices"), [prices.0.as_str()]);
        for view in ["reconcile_terms", "reconcile_gross"] {
            assert_eq!(signatures(view), [claims.0.as_str()]);
        }
        assert!(signatures("reconcile_base").is_empty());
        for sql in [&versions.0, &prices.0, &claims.0] {
            assert!(sql.contains("$1"));
            assert!(ids.iter().all(|id| !sql.contains(id.as_str())));
            assert!(!sql.contains(price));
        }
        assert!(
            claims
                .0
                .contains(r#""m"."version" = "k"."revision_number""#)
        );
        assert!(claims.0.contains(r#""p"."amendment_id" = "k"."price_id""#));
    }
}
