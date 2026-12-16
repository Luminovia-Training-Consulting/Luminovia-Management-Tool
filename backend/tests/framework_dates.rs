//! Exercise the full former worksheet parity matrix without Node, subprocesses
//! or machine timezone assumptions. Jiff is independent of CalendarDate.
#![cfg(feature = "finance-db")]

use jiff::{ToSpan, civil::Date};
use luminovia_backend::framework_payment::{FrameworkPaymentDates, framework_payment_dates};

const YEARS: [i32; 20] = [
    1, 4, 99, 100, 400, 1582, 1700, 1800, 1900, 1996, 1999, 2000, 2001, 2024, 2025, 2026, 2100,
    2400, 9998, 9999,
];

fn deadline(base: &str, days: i32) -> Option<String> {
    let date = base.parse::<Date>().ok()?;
    if date.year() < 1 || date.to_string() != base {
        return None;
    }
    Some(date.checked_add(days.days()).ok()?.to_string())
}

fn check([first, last, receipt, invoice]: [&str; 4]) {
    let valid_order =
        first.is_empty() || last.is_empty() || first.encode_utf16().le(last.encode_utf16());
    let interim = deadline(first, 30);
    let final_date = interim
        .as_ref()
        .filter(|_| valid_order)
        .and_then(|_| deadline(last, 14));
    let expected = FrameworkPaymentDates {
        valid_order,
        interim: interim.filter(|day| Some(day) < final_date.as_ref()),
        final_date,
        customer: deadline(receipt, 14),
        short_notice: deadline(invoice, 30),
    };
    assert_eq!(
        framework_payment_dates(first, last, receipt, invoice),
        expected,
        "first={first:?} last={last:?} receipt={receipt:?} invoice={invoice:?}"
    );
}

#[test]
fn framework_worksheet_matrix() {
    for case in [
        ["2026-10-14", "2026-10-29", "", ""],
        ["2026-10-14", "2026-10-30", "", ""],
        ["2026-10-14", "2026-11-04", "2026-12-20", "2024-01-30"],
        ["2026-11-04", "2026-11-03", "2026-11-05", "2026-02-29"],
        ["", "2026-11-03", "9999-12-31", "0000-01-01"],
        ["\u{10000}", "\u{E000}", "2024-02-29", "2024-01-31"],
        ["\u{E000}", "\u{10000}", "9999-12-17", "0001-01-31"],
    ] {
        check(case);
    }
    for year in YEARS {
        for month in 1..=12 {
            let last = format!("{year:04}-{month:02}-20");
            for day in 0..=32 {
                let first = format!("{year:04}-{month:02}-{day:02}");
                check([&first, &last, &first, &last]);
                check([&last, &first, &last, &first]);
            }
        }
    }
}

use luminovia_backend::invoice_submission::{parse_invoice_amount_cents, resolve_invoice_due_date};

#[test]
fn invoice_amount_matrix() {
    for (input, expected) in [
        ("", None),
        ("0", Some(0)),
        ("00", Some(0)),
        ("12,34", Some(1234)),
        ("12.3", Some(1230)),
        ("10000000000", None),
        ("9999999999.99", Some(999_999_999_999)),
        ("1.200,00", None),
        ("-1", None),
        ("3.", None),
        ("3,", None),
        ("12\n", Some(1200)),
        ("\u{FEFF}12.00\u{FEFF}", Some(1200)),
        ("\u{85}12\u{85}", None),
        ("\u{1c}12", None),
        ("\u{a0}12.34\u{2029}", Some(1234)),
        ("１２", None),
        ("½", None),
        ("🧪", None),
        ("1.000", None),
        ("1,2.3", None),
    ] {
        assert_eq!(parse_invoice_amount_cents(input), expected, "{input:?}");
    }
    for i in 0..8192_u64 {
        let whole = (i * 1931911) % 10_000_000_000;
        let fraction = (i * 37) % 100;
        let separator = if i % 2 == 1 { '.' } else { ',' };
        let input = format!("{whole:010}{separator}{fraction:02}");
        assert_eq!(
            parse_invoice_amount_cents(&input),
            Some(whole * 100 + fraction),
            "{input}"
        );
    }
}

#[test]
fn invoice_due_date_matrix() {
    for year in YEARS {
        for month in 1..=12 {
            for day in 0..=32 {
                let issue = format!("{year:04}-{month:02}-{day:02}");
                assert_eq!(
                    resolve_invoice_due_date(&issue, ""),
                    deadline(&issue, 30),
                    "{issue}"
                );
                if day > 0 {
                    assert_eq!(
                        resolve_invoice_due_date(&issue, &issue),
                        deadline(&issue, 0),
                        "{issue}"
                    );
                }
            }
        }
    }
    for (issue, due, expected) in [
        ("0000-01-01", "", None),
        ("2026-03-29", "2026-03-28", None),
        ("2026-03-29", "2026-04-29", Some("2026-04-29")),
        ("2026–03–29", "", None),
        ("2026-03-29T00:00:00Z", "", None),
        ("2026-03-29", " ", None),
        ("2026-02-01", "2026-02-30", None),
        ("2026-02-01\n", "", None),
        ("2026-02-01", "2026-02-01\n", None),
    ] {
        assert_eq!(
            resolve_invoice_due_date(issue, due).as_deref(),
            expected,
            "{issue:?} {due:?}"
        );
    }
}

#[test]
fn shared_invoice_contract() {
    let fixtures: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/invoice-contract.json")).unwrap();
    let amounts = fixtures["amounts"].as_array().unwrap();
    let dates = fixtures["dueDates"].as_array().unwrap();
    assert!(!amounts.is_empty() && !dates.is_empty());
    for row in amounts {
        assert_eq!(
            serde_json::json!(parse_invoice_amount_cents(row["input"].as_str().unwrap())),
            row.get("expectedCents").unwrap().clone(),
            "{}",
            row["id"]
        );
    }
    for row in dates {
        assert_eq!(
            serde_json::json!(resolve_invoice_due_date(
                row["issueDate"].as_str().unwrap(),
                row["dueDate"].as_str().unwrap()
            )),
            row.get("expectedDueDate").unwrap().clone(),
            "{}",
            row["id"]
        );
    }
}
