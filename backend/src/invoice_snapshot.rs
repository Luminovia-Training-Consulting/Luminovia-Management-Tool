//! Translate a single exact-count PostgREST snapshot to the invoice overview
//! contract. Decimal text comes directly from numeric::text, never a float.
use crate::{
    forecast_inputs::Currency,
    identifiers::UserId,
    invoice_ledger::{self, Amounts, Invoice, Payment, Status},
    invoice_overview::invoice_cents,
    invoice_submission::calendar_deadline,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "InvoiceSnapshotRow"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Row<'a> {
    id: &'a str,
    issued_on: &'a str,
    currency: &'a str,
    status: &'a str,
    labels: Vec<String>,
    total_amount: &'a str,
    user_id: &'a str,
    #[serde(borrow)]
    entries: Vec<Entry<'a>>,
    #[serde(borrow)]
    last_entry: Vec<Last<'a>>,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "InvoiceSnapshotEntry"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Entry<'a> {
    id: &'a str,
    amount: &'a str,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "InvoiceSnapshotLastEntry"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Last<'a> {
    id: &'a str,
}

fn currency_name(currency: Currency) -> &'static str {
    match currency {
        Currency::Aud => "AUD",
        Currency::Chf => "CHF",
        Currency::Eur => "EUR",
        Currency::Usd => "USD",
    }
}

fn decimal(cents: u128) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

fn amounts(currency: Currency, amounts: Amounts) -> Value {
    json!({"currency":currency_name(currency),"invoiced":decimal(amounts.invoiced_cents),
    "paid":decimal(amounts.paid_cents),"outstanding":decimal(amounts.outstanding_cents)})
}

/// None requests a new authorised overview. Never splice pages across snapshots.
/// Some(owner) is the user verified by Auth. None requests management scope.
pub fn overview(input: &[u8], range: &str, owner: Option<UserId>) -> Option<Vec<u8>> {
    let rows: Vec<Row<'_>> = serde_json::from_slice(input).ok()?;
    let n = rows.len();
    let expected = if n == 0 {
        "*/0".to_string()
    } else {
        format!("0-{}/{n}", n - 1)
    };
    if range != expected {
        return None;
    }
    // RLS can silently narrow a management read to just the caller. Only
    // finance.manage permits seeing more than one owner in a single read.
    // Empty and ambiguous scopes require the explicit server permission check.
    let first = rows.first()?.user_id.parse::<UserId>().ok()?;
    let mut multiple = false;
    let mut seen = std::collections::HashSet::new();
    let labels: Vec<Vec<_>> = rows
        .iter()
        .map(|row| row.labels.iter().map(String::as_str).collect())
        .collect();
    let mut invoices = Vec::with_capacity(n);
    let mut payments = Vec::with_capacity(n);
    for (row, labels) in rows.iter().zip(&labels) {
        let user = row.user_id.parse::<UserId>().ok()?;
        if owner.is_some_and(|expected| expected != user) {
            return None;
        }
        multiple |= user != first;
        let invoice = decode_invoice(
            row.id,
            row.issued_on,
            row.currency,
            row.status,
            labels,
            row.total_amount,
        )?;
        let id = invoice.id;
        invoices.push(invoice);
        // PostgREST can cap embedded children independently of Content-Range.
        // Compare the ordered prefix to an independently embedded final key.
        match (row.entries.last(), row.last_entry.as_slice()) {
            (None, []) => {}
            (Some(end), [last]) if end.id == last.id => {}
            _ => return None,
        }
        let mut previous = None;
        for entry in &row.entries {
            let key = crate::identifiers::parse_uuid_bytes(entry.id).ok()?;
            if previous.is_some_and(|p| p >= key) || !seen.insert(key) {
                return None;
            }
            previous = Some(key);
            payments.push(Payment {
                invoice_id: id,
                amount_cents: invoice_cents(entry.amount)?,
                voided: false,
            });
        }
    }
    if owner.is_none() && !multiple {
        return None;
    }
    encode(&invoices, &payments)
}

pub(crate) fn decode_invoice<'a>(
    id: &str,
    issued_on: &'a str,
    currency: &str,
    status: &str,
    labels: &'a [&'a str],
    amount: &str,
) -> Option<Invoice<'a>> {
    if !matches!(issued_on, "infinity" | "-infinity") && calendar_deadline(issued_on, 0).is_none() {
        return None;
    }
    Some(Invoice {
        id: u128::from_be_bytes(crate::identifiers::parse_uuid_bytes(id).ok()?),
        issued_on,
        currency: match currency {
            "AUD" => Currency::Aud,
            "CHF" => Currency::Chf,
            "EUR" => Currency::Eur,
            "USD" => Currency::Usd,
            _ => return None,
        },
        status: match status {
            "submitted" => Status::Submitted,
            "approved" => Status::Approved,
            "paid" => Status::Paid,
            "rejected" => Status::Rejected,
            "cancelled" => Status::Cancelled,
            _ => return None,
        },
        labels,
        total_cents: invoice_cents(amount)?,
    })
}

pub(crate) fn encode(invoices: &[Invoice<'_>], payments: &[Payment]) -> Option<Vec<u8>> {
    let report = invoice_ledger::invoice_history_overview(invoices, payments).ok()?;
    let totals: Vec<_> = report
        .totals
        .into_iter()
        .map(|(currency, total)| amounts(currency, total))
        .collect();
    let months: Vec<_> = report
        .months
        .into_iter()
        .map(|month| {
            let mut row = amounts(month.currency, month.amounts);
            row["month"] = json!(month.month);
            row
        })
        .collect();
    serde_json::to_vec(&json!({"labels":report.labels,"totals":totals,"months":months})).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    const OWNER: &str = "00000000-0000-0000-0000-000000000001";
    fn report(rows: &[Value], range: &str) -> Option<Vec<u8>> {
        overview(
            &serde_json::to_vec(rows).unwrap(),
            range,
            Some(OWNER.parse().unwrap()),
        )
    }
    fn row() -> Value {
        json!({"user_id":OWNER,"id":OWNER,"status":"approved","issued_on":"2027-01-03","currency":"EUR","total_amount":"10.10","entries":[],"last_entry":[],"labels":[]})
    }
    #[test]
    fn permission_and_exact_range_must_be_unambiguous() {
        assert!(report(&[], "*/0").is_none());
        let rows = [row()];
        assert!(report(&rows, "0-0/1").is_some());
        assert!(overview(&serde_json::to_vec(&rows).unwrap(), "0-0/1", None).is_none());
        for range in ["*/1", "*/*", "0-0/2", "1-1/2"] {
            assert!(report(&rows, range).is_none());
        }
        let mut foreign = row();
        foreign["user_id"] = json!("00000000-0000-0000-0000-000000000002");
        assert!(report(&[foreign], "0-0/1").is_none());
    }
    #[test]
    fn nested_caps_duplicates_and_subcents_never_produce_a_total() {
        assert!(report(&[row(), row()], "0-1/2").is_none());
        let mut r = row();
        r["entries"] = json!([{"id":OWNER,"amount":"4.22"}]);
        r["last_entry"] = json!([{"id":"00000000-0000-0000-0000-000000000002"}]);
        assert!(report(&[r.clone()], "0-0/1").is_none());
        r["last_entry"] = json!([{"id":OWNER}]);
        assert!(report(&[r.clone()], "0-0/1").is_some());
        r["entries"][0]["amount"] = json!("0.001");
        assert!(report(&[r], "0-0/1").is_none());
    }
}
