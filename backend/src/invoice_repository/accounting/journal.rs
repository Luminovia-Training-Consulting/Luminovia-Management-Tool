//! An original payment and its reversal belong to their own reporting days.
//! Only the necessary range of the authorized source ledgers is retrieved.
use super::*;
use crate::invoice_repository::{period::stamp, records::day, settlement::decimal};
use std::cmp::Reverse;
const CREDIT:&str="select id::text,reverses_id::text,invoice_id::text,created_at::text,created_at::text,currency,amount::text,reference
 from private.journal_credits where created_at>=$1::text::timestamptz and created_at<$2::text::timestamptz limit $3";
const REFUND:&str="select id::text,null::text,invoice_id::text,refunded_at::text,created_at::text,currency,amount::text,reference
 from private.journal_refunds where reverses_id is null and refunded_at>=$1::text::timestamptz and refunded_at<$2::text::timestamptz limit $3";
const REVERSED:&str="select id::text,reverses_id::text,invoice_id::text,created_at::text,created_at::text,currency,amount::text,original_reference
 from private.journal_refunds where reverses_id is not null and created_at>=$1::text::timestamptz and created_at<$2::text::timestamptz limit $3";
const REPAYMENT:&str="select id::text,null::text,correction_id::text,received_on::text,recorded_at::text,currency,amount::text,reference
 from private.journal_repayments where received_on>=$1::text::date and received_on<$2::text::date limit $3";
const VOIDED:&str="select id::text,id::text,correction_id::text,voided_at::text,voided_at::text,currency,amount::text,reference
 from private.journal_repayments where voided_at>=$1::text::timestamptz and voided_at<$2::text::timestamptz limit $3";
const EXPENSE:&str="select id::text,null::text,claim_id::text,paid_on::text,recorded_at::text,currency,approved_amount::text,payment_reference
 from private.journal_expenses where paid_on>=$1::text::date and paid_on<$2::text::date limit $3";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Range {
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
    if first > last || (last - first).whole_days() >= 366 {
        return Err(BAD);
    }
    let until = last
        .next_day()
        .map(|d| d.to_string())
        .unwrap_or_else(|| "10000-01-01".into());
    let (gross, finance, generated): (bool, bool, String) = sqlx::query_as(
        "select gross,finance,statement_timestamp()::text from private.analytics_actor",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let mut scopes = vec![];
    let mut parts = vec![];
    if gross {
        scopes.push("customer");
        parts.extend([
            ("customer_credit", CREDIT),
            ("customer_refund", REFUND),
            ("customer_refund", REVERSED),
        ]);
    }
    if finance {
        scopes.push("lecturer");
        parts.extend([
            ("lecturer_repayment", REPAYMENT),
            ("lecturer_repayment", VOIDED),
        ]);
        if expenses {
            parts.push(("expense_reimbursement", EXPENSE));
        }
    }
    if scopes.is_empty() {
        return Err(DENIED);
    }
    let mut totals = BTreeMap::<(String, &str), (i128, i128)>::new();
    let mut items = BTreeMap::new();
    for (kind, sql) in parts {
        let budget = 5001 - items.len();
        let rows = sqlx::query(sql)
            .bind(&p.p_from)
            .bind(&until)
            .bind(budget as i64)
            .fetch_all(&mut *db)
            .await?;
        if rows.len() >= budget {
            return Err(ReadError::TooLarge);
        }
        for row in rows {
            let s = |i: usize| row.try_get::<&str, _>(i);
            let currency = s(5)?;
            let n = i128::from(cents(s(6)?)?);
            if n <= 0 || s(7)?.is_empty() {
                return Err(INVALID);
            }
            let reverse: Option<String> = row.try_get(1)?;
            let sum = totals.entry((currency.to_owned(), kind)).or_default();
            if reverse.is_some() {
                sum.1 += n;
            } else {
                sum.0 += n;
            }
            let effective = day(s(3)?.get(..10).ok_or(INVALID)?).ok_or(INVALID)?;
            let recorded = stamp(s(4)?)?;
            let key = (
                Reverse(effective),
                Reverse(recorded),
                kind,
                s(0)?.to_owned(),
                reverse.clone(),
            );
            let event = json!({"kind":kind,"id":s(0)?,"reverses_id":reverse,"subject_id":s(2)?,"effective_on":effective.to_string(),
    "recorded_at":utc(recorded),"currency":currency,"amount":fixed(n)?,"reference":s(7)?});
            if items.insert(key, event).is_some() {
                return Err(INVALID);
            }
        }
    }
    let totals=totals.into_iter().map(|((currency,kind),(recorded,reversed))|json!({"kind":kind,"currency":currency,"recorded":decimal(recorded),"reversed":decimal(reversed),"net":decimal(recorded-reversed)})).collect::<Vec<_>>();
    Ok(
        json!({"schema_version":"luminovia.settlement-journal/1","from":p.p_from,"to":p.p_to,"generated_at":instant(&generated)?,
  "scopes":scopes,"items":items.into_values().collect::<Vec<_>>(),"totals":totals}),
    )
}
