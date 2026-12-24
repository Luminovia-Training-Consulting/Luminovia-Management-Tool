//! Calculates candidate payment dates for reviewer-confirmed framework use.
//!
//! The caller verifies that the framework applies. This module performs pure
//! calendar calculations for review.

use crate::invoice_submission::calendar_deadline;

/// Candidate deadlines in canonical `YYYY-MM-DD` form when available.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
pub struct FrameworkPaymentDates {
    /// Legacy lexical order of the service inputs, including malformed dates.
    pub valid_order: bool,
    /// First delivery plus 30 days, shown only when strictly before the final date.
    pub interim: Option<String>,
    /// Last agreed service date plus 14 days, gated by the first delivery deadline.
    pub final_date: Option<String>,
    /// Customer receipt plus 14 days, independent of the service dates.
    pub customer: Option<String>,
    /// Correct invoice receipt plus 30 days, independent of the other dates.
    pub short_notice: Option<String>,
}

/// Mirrors the browser's framework payment-date calculation.
///
/// An empty service input passes the order check. Nonempty inputs compare in
/// ECMAScript UTF-16 code-unit order, including malformed date strings. Rust
/// `&str` represents Unicode scalar sequences, which exclude lone surrogates.
pub fn framework_payment_dates(
    first_delivered: &str,
    last_agreed: &str,
    customer_receipt: &str,
    correct_invoice: &str,
) -> FrameworkPaymentDates {
    let possible_interim = calendar_deadline(first_delivered, 30);
    let valid_order = first_delivered.is_empty()
        || last_agreed.is_empty()
        || first_delivered
            .encode_utf16()
            .cmp(last_agreed.encode_utf16())
            .is_le();

    let final_date = if valid_order && possible_interim.is_some() {
        calendar_deadline(last_agreed, 14)
    } else {
        None
    };

    // Canonical date strings sort chronologically within the supported range.
    let interim = possible_interim.filter(|candidate| {
        final_date
            .as_ref()
            .is_some_and(|final_date| candidate < final_date)
    });

    FrameworkPaymentDates {
        valid_order,
        interim,
        final_date,
        customer: calendar_deadline(customer_receipt, 14),
        short_notice: calendar_deadline(correct_invoice, 30),
    }
}

#[cfg(test)]
mod tests {
    use super::framework_payment_dates;

    /// A final deadline on or before the interim candidate suppresses the interim.
    #[test]
    fn suppresses_interim_when_final_is_earlier_or_equal() {
        for (last_agreed, expected_final) in
            [("2026-10-29", "2026-11-12"), ("2026-10-30", "2026-11-13")]
        {
            let dates = framework_payment_dates("2026-10-14", last_agreed, "", "");

            assert!(dates.valid_order);
            assert_eq!(dates.final_date.as_deref(), Some(expected_final));
            assert_eq!(dates.interim, None);
            assert_eq!(dates.customer, None);
            assert_eq!(dates.short_notice, None);
        }
    }

    /// The four deadlines can coexist across month, leap-day, and year boundaries.
    #[test]
    fn calculates_all_four_deadlines() {
        let dates = framework_payment_dates("2026-10-14", "2026-11-04", "2026-12-20", "2024-01-30");

        assert!(dates.valid_order);
        assert_eq!(dates.interim.as_deref(), Some("2026-11-13"));
        assert_eq!(dates.final_date.as_deref(), Some("2026-11-18"));
        assert_eq!(dates.customer.as_deref(), Some("2027-01-03"));
        assert_eq!(dates.short_notice.as_deref(), Some("2024-02-29"));
    }

    /// Reversing the service dates suppresses only the service deadlines.
    #[test]
    fn keeps_receipt_deadlines_independent_of_service_order() {
        let dates = framework_payment_dates("2026-11-04", "2026-11-03", "2026-11-05", "2026-02-29");

        assert!(!dates.valid_order);
        assert_eq!(dates.interim, None);
        assert_eq!(dates.final_date, None);
        assert_eq!(dates.customer.as_deref(), Some("2026-11-19"));
        assert_eq!(dates.short_notice, None);

        let dates = framework_payment_dates("2026-11-04", "2026-11-03", "1900-02-29", "2000-02-29");

        assert_eq!(dates.customer, None);
        assert_eq!(dates.short_notice.as_deref(), Some("2000-03-30"));
    }

    /// The order check handles missing service dates before date validation.
    #[test]
    fn waits_for_both_service_dates() {
        for (first_delivered, last_agreed) in [("", "2026-11-03"), ("2026-11-03", "")] {
            let dates =
                framework_payment_dates(first_delivered, last_agreed, "9999-12-31", "0000-01-01");

            assert!(dates.valid_order);
            assert_eq!(dates.interim, None);
            assert_eq!(dates.final_date, None);
            assert_eq!(dates.customer, None);
            assert_eq!(dates.short_notice, None);
        }
    }

    /// A supplementary character sorts before U+E000 by its leading code unit.
    #[test]
    fn compares_malformed_service_inputs_in_utf16_order() {
        let supplementary = "\u{10000}";
        let private_use = "\u{E000}";

        assert!(framework_payment_dates(supplementary, private_use, "", "").valid_order);
        assert!(!framework_payment_dates(private_use, supplementary, "", "").valid_order);

        let dates = framework_payment_dates("2026-02-30", "2026-03-01", "", "");
        assert!(dates.valid_order);
        assert_eq!(dates.final_date, None);
        assert_eq!(dates.interim, None);
    }

    /// Each failed service deadline suppresses both service outputs. Receipt
    /// deadlines can still reach the last supported day.
    #[test]
    fn enforces_the_upper_date_boundary() {
        // The first delivery plus 30 days overflows. The last agreed date plus
        // 14 days would still fit.
        let dates = framework_payment_dates("9999-12-02", "9999-12-02", "9999-12-17", "9999-12-01");

        assert!(dates.valid_order);
        assert_eq!(dates.interim, None);
        assert_eq!(dates.final_date, None);
        assert_eq!(dates.customer.as_deref(), Some("9999-12-31"));
        assert_eq!(dates.short_notice.as_deref(), Some("9999-12-31"));

        // The interim candidate fits. The final candidate crosses into year 10000.
        let dates = framework_payment_dates("9999-11-01", "9999-12-18", "9999-12-18", "9999-12-02");

        assert!(dates.valid_order);
        assert_eq!(dates.interim, None);
        assert_eq!(dates.final_date, None);
        assert_eq!(dates.customer, None);
        assert_eq!(dates.short_notice, None);
    }
}
