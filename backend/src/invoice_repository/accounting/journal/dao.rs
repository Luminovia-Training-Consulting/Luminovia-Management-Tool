//! All authorized ledgers share a transaction snapshot and one row budget.
//! Date columns stay uncast in predicates so their indexes remain usable.
use super::{DENIED, INVALID, PgConnection, ReadError, Result};
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, ExprTrait, Query, SelectStatement, UnionType};

#[derive(Clone, Copy)]
pub(super) enum Ledger {
    Credit,
    Refund,
    RefundReversal,
    Repayment,
    Void,
    Expense,
}
impl Ledger {
    fn query(self, index: i32, from: &str, until: &str) -> SelectStatement {
        use Ledger::*;
        let (source, effective, recorded, subject, reversal) = match self {
            Credit => (
                "journal_credits",
                "created_at",
                "created_at",
                "invoice_id",
                Some("reverses_id"),
            ),
            Refund => (
                "journal_refunds",
                "refunded_at",
                "created_at",
                "invoice_id",
                None,
            ),
            RefundReversal => (
                "journal_refunds",
                "created_at",
                "created_at",
                "invoice_id",
                Some("reverses_id"),
            ),
            Repayment => (
                "journal_repayments",
                "received_on",
                "recorded_at",
                "correction_id",
                None,
            ),
            Void => (
                "journal_repayments",
                "voided_at",
                "voided_at",
                "correction_id",
                Some("id"),
            ),
            Expense => (
                "journal_expenses",
                "paid_on",
                "recorded_at",
                "claim_id",
                None,
            ),
        };
        let ty = if matches!(self, Repayment | Expense) {
            "date"
        } else {
            "timestamptz"
        };
        let bound = |s: &str| Expr::val(s.to_owned()).cast_as("text").cast_as(ty);
        let reference = match self {
            RefundReversal => "original_reference",
            Expense => "payment_reference",
            _ => "reference",
        };
        let amount = if matches!(self, Expense) {
            "approved_amount"
        } else {
            "amount"
        };
        let mut q = Query::select();
        q.expr(Expr::val(index).cast_as("integer"))
            .expr(text("id"))
            .expr(
                reversal
                    .map(text)
                    .unwrap_or_else(|| Expr::val(None::<String>).cast_as("text")),
            )
            .expr(text(subject))
            .expr(text(effective))
            .expr(text(recorded))
            .expr(text("currency"))
            .expr(text(amount))
            .expr(text(reference))
            .from(("private", source))
            .and_where(Expr::col(effective).gte(bound(from)))
            .and_where(Expr::col(effective).lt(bound(until)));
        match self {
            Refund => {
                q.and_where(Expr::col("reverses_id").is_null());
            }
            RefundReversal => {
                q.and_where(Expr::col("reverses_id").is_not_null());
            }
            _ => {}
        }
        q
    }
}
pub(super) struct Entry {
    pub kind: &'static str,
    pub id: String,
    pub reversal: Option<String>,
    pub subject: String,
    pub effective: String,
    pub recorded: String,
    pub currency: String,
    pub amount: String,
    pub reference: String,
}
type Record = (
    i32,
    String,
    Option<String>,
    String,
    String,
    String,
    String,
    String,
    String,
);
pub(super) async fn entries(
    db: &mut PgConnection,
    parts: &[(&'static str, Ledger)],
    from: &str,
    until: &str,
) -> Result<Vec<Entry>> {
    let mut sources = parts
        .iter()
        .enumerate()
        .map(|(index, (_, ledger))| ledger.query(index as i32, from, until));
    let mut q = sources.next().ok_or(DENIED)?;
    for next in sources {
        q.union(UnionType::All, next);
    }
    let (sql, args) = statement(q.limit(5001));
    let rows: Vec<Record> = sqlx::query_as_with(sql, args).fetch_all(db).await?;
    if rows.len() > 5000 {
        return Err(ReadError::TooLarge);
    }
    rows.into_iter()
        .map(
            |(index, id, reversal, subject, effective, recorded, currency, amount, reference)| {
                Ok(Entry {
                    kind: parts.get(index as usize).ok_or(INVALID)?.0,
                    id,
                    reversal,
                    subject,
                    effective,
                    recorded,
                    currency,
                    amount,
                    reference,
                })
            },
        )
        .collect()
}
