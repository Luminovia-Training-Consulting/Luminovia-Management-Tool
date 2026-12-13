//! Translate a single exact-count PostgREST snapshot to the invoice overview
//! contract. Decimal text comes directly from numeric::text, never a float.
use crate::{
    forecast_inputs::Currency,
    invoice_ledger::{self, Amounts, Invoice, Payment, Status},
    invoice_overview::invoice_cents,
    invoice_submission::calendar_deadline,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row<'a> {
    id: &'a str,
    issued_on: &'a str,
    currency: &'a str,
    status: &'a str,
    labels: Vec<String>,
    total_amount: &'a str,
    paid_amount: &'a str,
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
pub fn overview(input: &[u8], range: &str) -> Option<Vec<u8>> {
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
    let labels: Vec<Vec<_>> = rows
        .iter()
        .map(|row| row.labels.iter().map(String::as_str).collect())
        .collect();
    let mut invoices = Vec::with_capacity(n);
    let mut payments = Vec::with_capacity(n);
    for (row, labels) in rows.iter().zip(&labels) {
        let id = u128::from_be_bytes(crate::identifiers::parse_uuid_bytes(row.id).ok()?);
        if !matches!(row.issued_on, "infinity" | "-infinity")
            && calendar_deadline(row.issued_on, 0).is_none()
        {
            return None;
        }
        let currency = match row.currency {
            "AUD" => Currency::Aud,
            "CHF" => Currency::Chf,
            "EUR" => Currency::Eur,
            "USD" => Currency::Usd,
            _ => return None,
        };
        let status = match row.status {
            "submitted" => Status::Submitted,
            "approved" => Status::Approved,
            "paid" => Status::Paid,
            "rejected" => Status::Rejected,
            "cancelled" => Status::Cancelled,
            _ => return None,
        };
        invoices.push(Invoice {
            id,
            issued_on: row.issued_on,
            currency,
            status,
            labels,
            total_cents: invoice_cents(row.total_amount)?,
        });
        payments.push(Payment {
            invoice_id: id,
            amount_cents: invoice_cents(row.paid_amount)?,
            voided: false,
        });
    }
    let report = invoice_ledger::invoice_history_overview(&invoices, &payments).ok()?;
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
    #[test]
    fn exact_range_is_required_even_for_empty_results() {
        assert!(overview(b"[]", "*/0").is_some());
        for range in ["*/1", "*/*", "0-0/1", "1-1/2"] {
            assert!(overview(b"[]", range).is_none());
        }
    }
    #[test]
    fn duplicate_or_fractional_records_never_produce_a_total() {
        let mut row = json!({"id":"00000000-0000-0000-0000-000000000001","status":"approved","issued_on":"2027-01-03","currency":"EUR","total_amount":"10.10","paid_amount":"0","labels":[]});
        assert!(overview(&serde_json::to_vec(&[&row, &row]).unwrap(), "0-1/2").is_none());
        row["paid_amount"] = json!("0.001");
        assert!(overview(&serde_json::to_vec(&[row]).unwrap(), "0-0/1").is_none());
    }
}
