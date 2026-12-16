//! Statement and posting reads share one closed family of ledger projections.
//! Non-management views never retrieve bank references or credit reasons.
use super::{Entry, MAX_PAYMENTS, ReadError, bounded};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, LockType, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn invoice(
    db: &mut PgConnection,
    id: &str,
    company: bool,
) -> sqlx::Result<Option<PgRow>> {
    let mut q = Query::select();
    q.column("currency")
        .expr(text("total_amount"))
        .column("gross")
        .from(("private", "settlement_invoices"))
        .and_where(Expr::col("id").eq(uuid(id)));
    if company {
        q.and_where(Expr::col("member"));
    } else {
        q.column("number")
            .exprs(["document_id", "document_version_id"].map(text));
    }
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn lock(
    db: &mut PgConnection,
    id: &str,
) -> sqlx::Result<Option<(String, String)>> {
    let locale = Query::select()
        .column("datctype")
        .from(("pg_catalog", "pg_database"))
        .and_where(Expr::col("datname").eq(Func::cust("pg_catalog.current_database")))
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr(text("total_amount"))
            .expr(locale)
            .from_as(("private", "receivable_invoice_lock"), "i")
            .and_where(Expr::col(("i", "id")).eq(uuid(id)))
            .lock_with_tables(LockType::Update, ["i"]),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    Balance,
    Posting,
    History,
}
fn movements(id: &str, kind: Entry, scope: Scope) -> sea_query::SelectStatement {
    let table = match kind {
        Entry::Credit => "settlement_credits",
        Entry::Payment => "settlement_payments",
        Entry::Refund => "settlement_refunds",
    };
    let mut q = Query::select();
    q.exprs(["amount", "reverses_id"].map(text))
        .from_as(("private", table), "e")
        .and_where(Expr::col("invoice_id").eq(uuid(id)))
        .limit(MAX_PAYMENTS as u64 + 1);
    if scope != Scope::Balance {
        q.expr(text("id"));
        if scope == Scope::History || kind != Entry::Credit {
            q.column("reference");
        }
        if kind == Entry::Credit {
            q.expr(text("credit_note_id"));
        }
        if kind == Entry::Payment {
            q.expr(text("paid_at"));
        }
    }
    if scope == Scope::History {
        if kind != Entry::Payment {
            q.expr(text("created_at"));
        }
        if kind == Entry::Credit {
            q.column("reason");
        }
        if kind == Entry::Refund {
            q.expr(text("refunded_at"));
        }
        q.order_by(("e", "created_at"), Order::Asc)
            .order_by(("e", "id"), Order::Asc);
    }
    q
}
pub(super) async fn entries(
    db: &mut PgConnection,
    id: &str,
    kind: Entry,
    scope: Scope,
) -> Result<Vec<PgRow>, ReadError> {
    let (sql, args) = statement(&movements(id, kind, scope));
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn balance_reads_do_not_include_references_or_private_fields() {
        for family in [Entry::Credit, Entry::Payment, Entry::Refund] {
            let (sql, _) = statement(&movements("invoice", family, Scope::Balance));
            for hidden in [
                "reference",
                "reason",
                "paid_at",
                "credit_note_id",
                "refunded_at",
                "ORDER BY",
            ] {
                assert!(!sql.0.contains(hidden));
            }
            let (history, _) = statement(&movements("invoice", family, Scope::History));
            assert!(history.0.contains("ORDER BY"));
            assert!(history.0.contains("reference"));
        }
    }
}
