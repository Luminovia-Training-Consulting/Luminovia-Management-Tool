//! An original payment and its reversal belong to their own reporting days.
//! Only the necessary range of the authorized source ledgers is retrieved.
use super::*;
use crate::invoice_repository::{period::stamp, records::day, settlement::decimal};
use std::cmp::Reverse;
mod dao;
use dao::Ledger;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "AccountingSettlementWithExpensesInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Range {
    p_from: String,
    p_to: String,
}
pub(super) async fn read(db: &mut PgConnection, p: Range) -> Result<Value> {
    collect(db, p, false).await
}
pub(super) async fn with_expenses(db: &mut PgConnection, p: Range) -> Result<Value> {
    collect(db, p, true).await
}
async fn collect(db: &mut PgConnection, p: Range, expenses: bool) -> Result<Value> {
    let first = day(&p.p_from).ok_or(BAD)?;
    let last = day(&p.p_to).ok_or(BAD)?;
    if first > last || i64::from((last - first).get_days()) >= 366 {
        return Err(BAD);
    }
    let until = last
        .tomorrow()
        .ok()
        .map(|d| d.to_string())
        .unwrap_or_else(|| "10000-01-01".into());
    let (finance, gross) = super::dao::permissions(db).await?;
    let mut scopes = vec![];
    let mut parts = vec![];
    if gross {
        scopes.push("customer");
        parts.extend([
            ("customer_credit", Ledger::Credit),
            ("customer_refund", Ledger::Refund),
            ("customer_refund", Ledger::RefundReversal),
        ]);
    }
    if finance {
        scopes.push("lecturer");
        parts.extend([
            ("lecturer_repayment", Ledger::Repayment),
            ("lecturer_repayment", Ledger::Void),
        ]);
        if expenses {
            parts.push(("expense_reimbursement", Ledger::Expense));
        }
    }
    if scopes.is_empty() {
        return Err(DENIED);
    }
    let mut totals = BTreeMap::<(String, &str), (i128, i128)>::new();
    let mut items = BTreeMap::new();
    for entry in dao::entries(db, &parts, &p.p_from, &until).await? {
        let kind = entry.kind;
        let n = i128::from(cents(&entry.amount)?);
        if n <= 0 || entry.reference.is_empty() {
            return Err(INVALID);
        }
        let sum = totals.entry((entry.currency.clone(), kind)).or_default();
        if entry.reversal.is_some() {
            sum.1 += n;
        } else {
            sum.0 += n;
        }
        let effective = day(entry.effective.get(..10).ok_or(INVALID)?).ok_or(INVALID)?;
        let recorded = stamp(&entry.recorded)?;
        let event = json!({"kind":kind,"id":entry.id,"reverses_id":entry.reversal,"subject_id":entry.subject,"effective_on":effective.to_string(),
"recorded_at":utc(recorded),"currency":entry.currency,"amount":fixed(n)?,"reference":entry.reference});
        let key = (
            Reverse(effective),
            Reverse(recorded),
            kind,
            entry.id,
            entry.reversal,
        );
        if items.insert(key, event).is_some() {
            return Err(INVALID);
        }
    }
    let totals=totals.into_iter().map(|((currency,kind),(recorded,reversed))|json!({"kind":kind,"currency":currency,"recorded":decimal(recorded),"reversed":decimal(reversed),"net":decimal(recorded-reversed)})).collect::<Vec<_>>();
    Ok(
        json!({"schema_version":"luminovia.settlement-journal/1","from":p.p_from,"to":p.p_to,"generated_at":utc(jiff::Timestamp::now()),
  "scopes":scopes,"items":items.into_values().collect::<Vec<_>>(),"totals":totals}),
    )
}
