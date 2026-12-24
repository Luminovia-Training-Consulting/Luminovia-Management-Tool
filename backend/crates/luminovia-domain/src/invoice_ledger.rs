//! Comparison implementation of private.invoice_history_overview. The caller
//! supplies a complete, already authorized snapshot, never a filtered page.
//! PostgreSQL retains scope checks and the live report.

use crate::forecast_inputs::Currency;
use crate::invoice_submission::calendar_deadline;
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Submitted,
    Approved,
    Paid,
    Rejected,
    Cancelled,
}

/// UUIDs are represented by their 128 bits. Amounts are original-currency cents.
#[derive(Clone, Copy)]
pub struct Invoice<'a> {
    pub id: u128,
    pub issued_on: &'a str,
    pub currency: Currency,
    pub total_cents: u64,
    pub status: Status,
    pub labels: &'a [&'a str],
}

/// One payment_records row. The invoice supplies both currency and issue month.
#[derive(Clone, Copy)]
pub struct Payment {
    pub invoice_id: u128,
    pub amount_cents: u64,
    pub voided: bool,
}

/// Even a slice of usize::MAX rows of u64 cents fits in u128 on 64-bit hosts.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Amounts {
    pub invoiced_cents: u128,
    pub paid_cents: u128,
    pub outstanding_cents: u128,
}

impl Amounts {
    fn add(&mut self, other: Self) {
        self.invoiced_cents += other.invoiced_cents;
        self.paid_cents += other.paid_cents;
        self.outstanding_cents += other.outstanding_cents;
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct Month<'a> {
    pub currency: Currency,
    pub month: &'a str,
    pub amounts: Amounts,
}

#[derive(Debug, Default, Eq, PartialEq)]
pub struct Overview<'a> {
    pub labels: Vec<&'a str>,
    pub totals: Vec<(Currency, Amounts)>,
    pub months: Vec<Month<'a>>,
}

#[derive(Debug, Eq, PartialEq)]
pub struct DuplicateInvoice;

/// Includes distinct labels from every scoped invoice in bytewise order.
/// Only dates in 0001–9999 contribute to amounts. The twelve-month limit
/// applies to populated issue months per currency, never to lifetime totals.
pub fn invoice_history_overview<'a>(
    invoices: &[Invoice<'a>],
    payments: &[Payment],
) -> Result<Overview<'a>, DuplicateInvoice> {
    let mut paid = HashMap::with_capacity(invoices.len());
    let mut labels = BTreeSet::new();
    for invoice in invoices {
        if paid.insert(invoice.id, 0_u128).is_some() {
            return Err(DuplicateInvoice);
        }
        labels.extend(invoice.labels.iter().copied());
    }
    for payment in payments.iter().filter(|row| !row.voided) {
        if let Some(sum) = paid.get_mut(&payment.invoice_id) {
            *sum += u128::from(payment.amount_cents);
        }
    }

    let mut report = Overview {
        labels: labels.into_iter().collect(),
        ..Overview::default()
    };
    // ISO code order, independent of input order or enum discriminants.
    for currency in [Currency::Aud, Currency::Chf, Currency::Eur, Currency::Usd] {
        let mut months = BTreeMap::<&str, Amounts>::new();
        let mut total = Amounts::default();
        for invoice in invoices.iter().filter(|row| row.currency == currency) {
            if calendar_deadline(invoice.issued_on, 0).is_none() {
                continue;
            }
            let paid_cents = paid[&invoice.id];
            let invoiced_cents = match invoice.status {
                Status::Rejected | Status::Cancelled => 0,
                Status::Submitted | Status::Approved | Status::Paid => {
                    u128::from(invoice.total_cents)
                }
            };
            // Retain receipts even after cancellation. Overpayments must
            // never offset another invoice's outstanding balance.
            let amounts = Amounts {
                invoiced_cents,
                paid_cents,
                outstanding_cents: invoiced_cents.saturating_sub(paid_cents),
            };
            total.add(amounts);
            months
                .entry(&invoice.issued_on[..7])
                .or_default()
                .add(amounts);
        }
        if !months.is_empty() {
            report.totals.push((currency, total));
            let skip = months.len().saturating_sub(12);
            report
                .months
                .extend(months.into_iter().skip(skip).map(|(month, amounts)| Month {
                    currency,
                    month,
                    amounts,
                }));
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Currency::{Aud, Chf, Eur, Usd};

    fn invoice(id: u128, total_cents: u64) -> Invoice<'static> {
        Invoice {
            id,
            total_cents,
            issued_on: "2026-11-01",
            currency: Eur,
            status: Status::Approved,
            labels: &[],
        }
    }

    fn payment(invoice_id: u128, amount_cents: u64) -> Payment {
        Payment {
            invoice_id,
            amount_cents,
            voided: false,
        }
    }

    fn amounts(invoiced_cents: u128, paid_cents: u128, outstanding_cents: u128) -> Amounts {
        Amounts {
            invoiced_cents,
            paid_cents,
            outstanding_cents,
        }
    }

    #[test]
    fn empty_scope_and_duplicate_invoice() {
        assert_eq!(
            invoice_history_overview(&[], &[payment(8, 15)]),
            Ok(Overview::default())
        );
        assert_eq!(
            invoice_history_overview(&[invoice(1, 100); 2], &[]),
            Err(DuplicateInvoice)
        );
    }

    #[test]
    fn receipts_survive_cancellation_and_overpayments_are_clamped_per_invoice() {
        let rows = [
            Invoice {
                status: Status::Paid,
                ..invoice(1, 100)
            },
            Invoice {
                status: Status::Submitted,
                ..invoice(2, 200)
            },
            Invoice {
                status: Status::Cancelled,
                ..invoice(3, 300)
            },
            Invoice {
                status: Status::Rejected,
                currency: Chf,
                ..invoice(4, 400)
            },
        ];
        let receipts = [
            payment(1, 90),
            payment(1, 30),
            payment(3, 1),
            payment(9, 1000),
        ];
        let result = invoice_history_overview(&rows, &receipts).unwrap();
        assert_eq!(
            result.totals,
            [(Chf, amounts(0, 0, 0)), (Eur, amounts(300, 121, 200))]
        );
        assert_eq!(result.months[0].amounts, Amounts::default());
    }

    #[test]
    fn date_bounds_and_legacy_dates_preserve_all_labels() {
        let dates = [
            "0001-01-01",
            "9999-12-31",
            "2024-02-29",
            "1900-02-29",
            "0000-01-01",
            "10000-01-01",
            "0001-01-01 BC",
            "-infinity",
            "infinity",
        ];
        let rows: Vec<_> = dates
            .iter()
            .enumerate()
            .map(|(i, date)| Invoice {
                issued_on: date,
                currency: Usd,
                labels: if i < 3 { &["z"] } else { &["A", "a", "z"] },
                ..invoice(i as u128, 1)
            })
            .collect();
        let result = invoice_history_overview(&rows, &[payment(8, 3)]).unwrap();
        assert_eq!(result.labels, ["A", "a", "z"]);
        assert_eq!(result.totals, [(Usd, amounts(3, 0, 3))]);
        assert_eq!(
            result.months.iter().map(|m| m.month).collect::<Vec<_>>(),
            ["0001-01", "2024-02", "9999-12"]
        );
    }

    #[test]
    fn matches_lecturer_invoice_history_db_fixture() {
        // Same owner scope as scripts/lecturer-invoice-history-db-tests.mjs.
        let dates: Vec<_> = (0..18)
            .map(|i| format!("{}-{:02}-01", 2024 + i / 12, 1 + i % 12))
            .collect();
        let mut rows: Vec<_> = (1..=1201)
            .map(|seq| Invoice {
                issued_on: &dates[seq % 18],
                labels: &["Fictional"],
                ..invoice(seq as u128, 10001)
            })
            .collect();
        rows.extend([
            Invoice {
                labels: &["Urgent"],
                ..invoice(1202, 12347)
            },
            Invoice {
                currency: Aud,
                ..invoice(1203, 5005)
            },
            invoice(1204, 6661),
            Invoice {
                status: Status::Rejected,
                ..invoice(1205, 3009)
            },
            Invoice {
                issued_on: "infinity",
                labels: &["Inherited"],
                ..invoice(1206, 1903)
            },
        ]);
        let payments = [
            payment(1202, 2345),
            Payment {
                voided: true,
                ..payment(1202, 347)
            },
            payment(1204, 6661),
            payment(1205, 999),
        ];
        let result = invoice_history_overview(&rows, &payments).unwrap();
        assert_eq!(result.labels, ["Fictional", "Inherited", "Urgent"]);
        let aud = amounts(5005, 0, 5005);
        assert_eq!(
            result.totals,
            [(Aud, aud), (Eur, amounts(12_030_209, 10_005, 12_021_203))]
        );
        let mut months = vec![Month {
            currency: Aud,
            month: "2026-11",
            amounts: aud,
        }];
        for month in [
            "2024-08", "2024-09", "2024-10", "2024-11", "2024-12", "2025-01", "2025-02", "2025-03",
            "2025-04", "2025-05", "2025-06",
        ] {
            let cents = if month <= "2025-02" { 670067 } else { 660066 };
            months.push(Month {
                currency: Eur,
                month,
                amounts: amounts(cents, 0, cents),
            });
        }
        months.push(Month {
            currency: Eur,
            month: "2026-11",
            amounts: amounts(19008, 10005, 10002),
        });
        assert_eq!(result.months, months);
    }
}
