//! Pure German statutory dunning (*Mahnwesen*) assessment and § 288 BGB
//! default-interest calculations.

use jiff::Span;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

/// Default German base interest rate (*Basiszinssatz*) in basis points (1.27%).
pub const DEFAULT_BASE_RATE_BPS: i32 = 127;

/// Minimum supported base rate in basis points (-5.00%).
pub const MIN_BASE_RATE_BPS: i32 = -500;

/// Maximum supported base rate in basis points (20.00%).
pub const MAX_BASE_RATE_BPS: i32 = 2000;

/// Statutory § 288 Abs. 5 BGB B2B flat recovery fee in cents (40,00 EUR).
pub const B2B_FLAT_FEE_CENTS: i64 = 4000;

const B2B_INTEREST_MARGIN_BPS: i32 = 900;
const B2C_INTEREST_MARGIN_BPS: i32 = 500;

/// Escalation stage of a dunning notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DunningStage {
    Stage1Reminder,
    Stage2FirstNotice,
    Stage3FinalNotice,
}

/// Debtor classification used for § 288 BGB default interest and flat-fee rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomerType {
    Business,
    Consumer,
}

/// Input parameters for evaluating an overdue invoice notice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DunningInput {
    pub invoice_number: String,
    pub recipient_name: String,
    pub currency: String,
    pub principal_cents: i64,
    pub due_date: String,
    pub as_of_date: String,
    pub customer_type: CustomerType,
    #[serde(default)]
    pub stage_override: Option<DunningStage>,
    #[serde(default)]
    pub base_rate_bps: Option<i32>,
    #[serde(default)]
    pub dunning_fee_cents: Option<i64>,
    #[serde(default)]
    pub include_b2b_flat_fee: bool,
    #[serde(default)]
    pub payment_grace_days: Option<u8>,
}

/// Evaluated dunning notice amounts, dates, and formal German notice copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DunningAssessment {
    pub invoice_number: String,
    pub recipient_name: String,
    pub currency: String,
    pub stage: DunningStage,
    pub stage_number: u8,
    pub stage_label_de: String,
    pub overdue_days: i64,
    pub due_date: String,
    pub as_of_date: String,
    pub new_due_date: String,
    pub principal_cents: i64,
    pub interest_rate_bps: i32,
    pub interest_cents: i64,
    pub dunning_fee_cents: i64,
    pub b2b_flat_fee_cents: i64,
    pub total_due_cents: i64,
    pub subject_de: String,
    pub body_de: String,
}

/// Errors produced when validating or evaluating a dunning request.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DunningError {
    #[error("invoice_number must not be empty")]
    EmptyInvoiceNumber,
    #[error("recipient_name must not be empty")]
    EmptyRecipientName,
    #[error("currency must be 3 uppercase ASCII letters")]
    InvalidCurrency,
    #[error("principal_cents must be greater than zero")]
    NonPositivePrincipal,
    #[error("dunning_fee_cents must not be negative")]
    NegativeDunningFee,
    #[error("base_rate_bps {0} is out of allowed range (-500..=2000)")]
    BaseRateOutOfRange(i32),
    #[error("invalid {field}: expected YYYY-MM-DD calendar date")]
    InvalidDate { field: &'static str },
    #[error("invoice is not overdue (due {due_date}, as of {as_of_date})")]
    NotOverdue {
        due_date: String,
        as_of_date: String,
    },
    #[error("date calculation overflow")]
    DateOverflow,
    #[error("monetary calculation overflow")]
    AmountOverflow,
}

/// Evaluates an overdue invoice according to German § 288 BGB default-interest
/// rules and generates the matching German notice subject and body text.
pub fn evaluate_dunning(input: &DunningInput) -> Result<DunningAssessment, DunningError> {
    let invoice_number = input.invoice_number.trim();
    if invoice_number.is_empty() {
        return Err(DunningError::EmptyInvoiceNumber);
    }

    let recipient_name = input.recipient_name.trim();
    if recipient_name.is_empty() {
        return Err(DunningError::EmptyRecipientName);
    }

    if !is_valid_currency(&input.currency) {
        return Err(DunningError::InvalidCurrency);
    }

    if input.principal_cents <= 0 {
        return Err(DunningError::NonPositivePrincipal);
    }

    let base_rate_bps = input.base_rate_bps.unwrap_or(DEFAULT_BASE_RATE_BPS);
    if !(MIN_BASE_RATE_BPS..=MAX_BASE_RATE_BPS).contains(&base_rate_bps) {
        return Err(DunningError::BaseRateOutOfRange(base_rate_bps));
    }

    let due_date =
        parse_iso_date(&input.due_date).ok_or(DunningError::InvalidDate { field: "due_date" })?;
    let as_of_date = parse_iso_date(&input.as_of_date).ok_or(DunningError::InvalidDate {
        field: "as_of_date",
    })?;

    let overdue_days = i64::from(
        due_date
            .until(as_of_date)
            .map_err(|_| DunningError::DateOverflow)?
            .get_days(),
    );
    if overdue_days <= 0 {
        return Err(DunningError::NotOverdue {
            due_date: format_iso_date(due_date),
            as_of_date: format_iso_date(as_of_date),
        });
    }

    let stage = input
        .stage_override
        .unwrap_or_else(|| auto_stage(overdue_days));
    let (stage_number, stage_label_de, default_fee_cents, default_grace_days) =
        stage_metadata(stage);

    let dunning_fee_cents = input.dunning_fee_cents.unwrap_or(default_fee_cents);
    if dunning_fee_cents < 0 {
        return Err(DunningError::NegativeDunningFee);
    }

    let margin_bps = match input.customer_type {
        CustomerType::Business => B2B_INTEREST_MARGIN_BPS,
        CustomerType::Consumer => B2C_INTEREST_MARGIN_BPS,
    };
    let interest_rate_bps = base_rate_bps
        .checked_add(margin_bps)
        .ok_or(DunningError::AmountOverflow)?;
    let interest_cents =
        compute_default_interest_cents(input.principal_cents, interest_rate_bps, overdue_days)?;

    let b2b_flat_fee_cents =
        if input.include_b2b_flat_fee && input.customer_type == CustomerType::Business {
            B2B_FLAT_FEE_CENTS
        } else {
            0
        };

    let total_due_cents = input
        .principal_cents
        .checked_add(interest_cents)
        .and_then(|sum| sum.checked_add(dunning_fee_cents))
        .and_then(|sum| sum.checked_add(b2b_flat_fee_cents))
        .ok_or(DunningError::AmountOverflow)?;

    let grace_days = input.payment_grace_days.unwrap_or(default_grace_days);
    let grace_span = Span::new()
        .try_days(i64::from(grace_days))
        .map_err(|_| DunningError::DateOverflow)?;
    let new_due_date = as_of_date
        .checked_add(grace_span)
        .map_err(|_| DunningError::DateOverflow)?;

    let due_date_iso = format_iso_date(due_date);
    let as_of_date_iso = format_iso_date(as_of_date);
    let new_due_date_iso = format_iso_date(new_due_date);

    let subject_de = format!("{stage_label_de} – Rechnung {invoice_number}");
    let body_de = render_body_de(&NoticeContext {
        stage,
        invoice_number,
        recipient_name,
        currency: &input.currency,
        due_date,
        new_due_date,
        overdue_days,
        principal_cents: input.principal_cents,
        interest_rate_bps,
        interest_cents,
        dunning_fee_cents,
        b2b_flat_fee_cents,
        total_due_cents,
    });

    Ok(DunningAssessment {
        invoice_number: invoice_number.to_string(),
        recipient_name: recipient_name.to_string(),
        currency: input.currency.clone(),
        stage,
        stage_number,
        stage_label_de: stage_label_de.to_string(),
        overdue_days,
        due_date: due_date_iso,
        as_of_date: as_of_date_iso,
        new_due_date: new_due_date_iso,
        principal_cents: input.principal_cents,
        interest_rate_bps,
        interest_cents,
        dunning_fee_cents,
        b2b_flat_fee_cents,
        total_due_cents,
        subject_de,
        body_de,
    })
}

fn auto_stage(overdue_days: i64) -> DunningStage {
    match overdue_days {
        1..=14 => DunningStage::Stage1Reminder,
        15..=29 => DunningStage::Stage2FirstNotice,
        _ => DunningStage::Stage3FinalNotice,
    }
}

fn stage_metadata(stage: DunningStage) -> (u8, &'static str, i64, u8) {
    match stage {
        DunningStage::Stage1Reminder => (1, "Zahlungserinnerung", 0, 14),
        DunningStage::Stage2FirstNotice => (2, "1. Mahnung", 500, 10),
        DunningStage::Stage3FinalNotice => (3, "Letzte Mahnung", 1500, 7),
    }
}

fn compute_default_interest_cents(
    principal_cents: i64,
    interest_rate_bps: i32,
    overdue_days: i64,
) -> Result<i64, DunningError> {
    if interest_rate_bps <= 0 {
        return Ok(0);
    }

    // Actual/365 with basis points (1% = 100 bps), half-away-from-zero rounding.
    let denom: i128 = 10_000 * 365;
    let numerator = i128::from(principal_cents)
        .checked_mul(i128::from(interest_rate_bps))
        .and_then(|v| v.checked_mul(i128::from(overdue_days)))
        .ok_or(DunningError::AmountOverflow)?;
    let rounded = numerator
        .checked_add(denom / 2)
        .ok_or(DunningError::AmountOverflow)?
        / denom;
    i64::try_from(rounded).map_err(|_| DunningError::AmountOverflow)
}

struct NoticeContext<'a> {
    stage: DunningStage,
    invoice_number: &'a str,
    recipient_name: &'a str,
    currency: &'a str,
    due_date: Date,
    new_due_date: Date,
    overdue_days: i64,
    principal_cents: i64,
    interest_rate_bps: i32,
    interest_cents: i64,
    dunning_fee_cents: i64,
    b2b_flat_fee_cents: i64,
    total_due_cents: i64,
}

fn render_body_de(ctx: &NoticeContext<'_>) -> String {
    let due_de = format_date_de(ctx.due_date);
    let new_due_de = format_date_de(ctx.new_due_date);
    let day_word = if ctx.overdue_days == 1 {
        "Tag"
    } else {
        "Tagen"
    };
    let invoice_number = ctx.invoice_number;
    let overdue_days = ctx.overdue_days;
    let currency = ctx.currency;

    let opening = match ctx.stage {
        DunningStage::Stage1Reminder => format!(
            "bei der Überprüfung unserer offenen Posten haben wir festgestellt, dass die Rechnung {invoice_number} (fällig am {due_de}) seit {overdue_days} {day_word} noch nicht beglichen wurde. Sicher ist die Zahlung lediglich in Vergessenheit geraten."
        ),
        DunningStage::Stage2FirstNotice => format!(
            "trotz unserer bisherigen Zahlungserinnerung ist für die Rechnung {invoice_number} (fällig am {due_de}) seit {overdue_days} {day_word} noch kein Zahlungseingang erfolgt."
        ),
        DunningStage::Stage3FinalNotice => format!(
            "leider haben wir trotz vorheriger Mahnungen bis heute keinen Zahlungseingang für die Rechnung {invoice_number} (fällig am {due_de}, {overdue_days} {day_word} überfällig) feststellen können. Wir fordern Sie hiermit letztmalig zur Begleichung auf."
        ),
    };

    let mut breakdown = format!(
        "- Offener Rechnungsbetrag: {}\n",
        format_money_de(ctx.principal_cents, currency)
    );
    if ctx.interest_cents > 0 {
        breakdown.push_str(&format!(
            "- Verzugszinsen (§ 288 BGB, {} % p. a., {overdue_days} {day_word}): {}\n",
            format_bps_de(ctx.interest_rate_bps),
            format_money_de(ctx.interest_cents, currency)
        ));
    }
    if ctx.dunning_fee_cents > 0 {
        breakdown.push_str(&format!(
            "- Mahngebühr: {}\n",
            format_money_de(ctx.dunning_fee_cents, currency)
        ));
    }
    if ctx.b2b_flat_fee_cents > 0 {
        breakdown.push_str(&format!(
            "- Kostenpauschale (§ 288 Abs. 5 BGB): {}\n",
            format_money_de(ctx.b2b_flat_fee_cents, currency)
        ));
    }
    breakdown.push_str(&format!(
        "- Gesamtbetrag: {}",
        format_money_de(ctx.total_due_cents, currency)
    ));

    let closing = match ctx.stage {
        DunningStage::Stage1Reminder => format!(
            "Bitte überweisen Sie den Gesamtbetrag bis zum {new_due_de} unter Angabe der Rechnungsnummer {invoice_number}. Sollte sich diese Erinnerung mit Ihrer Zahlung überschnitten haben, betrachten Sie sie bitte als gegenstandslos."
        ),
        DunningStage::Stage2FirstNotice => format!(
            "Bitte veranlassen Sie die Zahlung des Gesamtbetrags bis spätestens {new_due_de} unter Angabe der Rechnungsnummer {invoice_number}, um weitere Mahnmaßnahmen und zusätzliche Kosten zu vermeiden."
        ),
        DunningStage::Stage3FinalNotice => format!(
            "Sollte der Gesamtbetrag nicht bis spätestens {new_due_de} unter Angabe der Rechnungsnummer {invoice_number} auf unserem Konto eingehen, behalten wir uns vor, die Forderung ohne weitere Ankündigung im Rahmen des gerichtlichen Mahnverfahrens oder durch weitere rechtliche Schritte geltend zu machen."
        ),
    };

    format!(
        "Empfänger: {}\n\nSehr geehrte Damen und Herren,\n\n{opening}\n\nAufstellung:\n{breakdown}\n\n{closing}\n\nMit freundlichen Grüßen\nIhre Buchhaltung",
        ctx.recipient_name
    )
}

fn is_valid_currency(currency: &str) -> bool {
    currency.len() == 3 && currency.bytes().all(|b| b.is_ascii_uppercase())
}

fn parse_iso_date(raw: &str) -> Option<Date> {
    let bytes = raw.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    if !bytes[0..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let year = raw[0..4].parse::<i16>().ok()?;
    let month = raw[5..7].parse::<i8>().ok()?;
    let day = raw[8..10].parse::<i8>().ok()?;
    if year < 1 {
        return None;
    }
    Date::new(year, month, day).ok()
}

fn format_iso_date(date: Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

fn format_date_de(date: Date) -> String {
    format!("{:02}.{:02}.{:04}", date.day(), date.month(), date.year())
}

fn format_money_de(cents: i64, currency: &str) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.unsigned_abs();
    let whole = abs / 100;
    let frac = abs % 100;
    let whole_grouped = group_thousands_de(whole);
    format!("{sign}{whole_grouped},{frac:02} {currency}")
}

fn format_bps_de(bps: i32) -> String {
    let sign = if bps < 0 { "-" } else { "" };
    let abs = bps.unsigned_abs();
    format!("{sign}{},{:02}", abs / 100, abs % 100)
}

fn group_thousands_de(value: u64) -> String {
    let digits = value.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push('.');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_input(due_date: &str, as_of_date: &str) -> DunningInput {
        DunningInput {
            invoice_number: "RE-2026-042".to_string(),
            recipient_name: "Musterkunde GmbH".to_string(),
            currency: "EUR".to_string(),
            principal_cents: 100_000,
            due_date: due_date.to_string(),
            as_of_date: as_of_date.to_string(),
            customer_type: CustomerType::Business,
            stage_override: None,
            base_rate_bps: None,
            dunning_fee_cents: None,
            include_b2b_flat_fee: true,
            payment_grace_days: None,
        }
    }

    #[test]
    fn evaluates_b2b_and_b2c_statutory_interest_and_flat_fee() -> Result<(), DunningError> {
        // 365 days overdue on 1,000.00 EUR makes bps directly equal cents / 10.
        let b2b = evaluate_dunning(&base_input("2025-12-25", "2026-12-25"))?;
        assert_eq!(b2b.overdue_days, 365);
        assert_eq!(b2b.stage, DunningStage::Stage3FinalNotice);
        assert_eq!(b2b.stage_number, 3);
        assert_eq!(b2b.interest_rate_bps, 1027);
        assert_eq!(b2b.interest_cents, 10_270);
        assert_eq!(b2b.dunning_fee_cents, 1500);
        assert_eq!(b2b.b2b_flat_fee_cents, 4000);
        assert_eq!(b2b.total_due_cents, 115_770);
        assert_eq!(b2b.new_due_date, "2027-01-01");
        assert!(b2b.subject_de.contains("Letzte Mahnung"));
        assert!(b2b.body_de.contains("40,00 EUR"));
        assert!(b2b.body_de.contains("10,27 % p. a."));

        let mut b2c_input = base_input("2025-12-25", "2026-12-25");
        b2c_input.customer_type = CustomerType::Consumer;
        b2c_input.include_b2b_flat_fee = true;
        let b2c = evaluate_dunning(&b2c_input)?;
        assert_eq!(b2c.interest_rate_bps, 627);
        assert_eq!(b2c.interest_cents, 6_270);
        assert_eq!(b2c.b2b_flat_fee_cents, 0);
        assert_eq!(b2c.total_due_cents, 107_770);
        assert!(!b2c.body_de.contains("Kostenpauschale"));
        Ok(())
    }

    #[test]
    fn handles_stage_day_boundaries_and_non_overdue_error() -> Result<(), DunningError> {
        let same_day = evaluate_dunning(&base_input("2026-12-25", "2026-12-25"));
        assert_eq!(
            same_day,
            Err(DunningError::NotOverdue {
                due_date: "2026-12-25".to_string(),
                as_of_date: "2026-12-25".to_string(),
            })
        );

        let future_due = evaluate_dunning(&base_input("2026-12-26", "2026-12-25"));
        assert!(matches!(future_due, Err(DunningError::NotOverdue { .. })));

        let cases = [
            (
                "2026-12-01",
                "2026-12-02",
                1,
                DunningStage::Stage1Reminder,
                1,
                0,
                "2026-12-16",
            ),
            (
                "2026-12-01",
                "2026-12-15",
                14,
                DunningStage::Stage1Reminder,
                1,
                0,
                "2026-12-29",
            ),
            (
                "2026-12-01",
                "2026-12-16",
                15,
                DunningStage::Stage2FirstNotice,
                2,
                500,
                "2026-12-26",
            ),
            (
                "2026-12-01",
                "2026-12-30",
                29,
                DunningStage::Stage2FirstNotice,
                2,
                500,
                "2027-01-09",
            ),
            (
                "2026-12-01",
                "2026-12-31",
                30,
                DunningStage::Stage3FinalNotice,
                3,
                1500,
                "2027-01-07",
            ),
        ];
        for (due, as_of, days, stage, num, fee, new_due) in cases {
            let assessed = evaluate_dunning(&base_input(due, as_of))?;
            assert_eq!(assessed.overdue_days, days);
            assert_eq!(assessed.stage, stage);
            assert_eq!(assessed.stage_number, num);
            assert_eq!(assessed.dunning_fee_cents, fee);
            assert_eq!(assessed.new_due_date, new_due);
        }
        Ok(())
    }

    #[test]
    fn supports_stage_override_custom_rates_fees_and_overflow_checks() -> Result<(), DunningError> {
        let mut input = base_input("2026-12-01", "2026-12-05");
        input.stage_override = Some(DunningStage::Stage2FirstNotice);
        input.dunning_fee_cents = Some(750);
        input.payment_grace_days = Some(5);
        input.include_b2b_flat_fee = false;
        input.base_rate_bps = Some(-500);
        input.customer_type = CustomerType::Consumer;

        let assessed = evaluate_dunning(&input)?;
        assert_eq!(assessed.overdue_days, 4);
        assert_eq!(assessed.stage, DunningStage::Stage2FirstNotice);
        assert_eq!(assessed.interest_rate_bps, 0);
        assert_eq!(assessed.interest_cents, 0);
        assert_eq!(assessed.dunning_fee_cents, 750);
        assert_eq!(assessed.b2b_flat_fee_cents, 0);
        assert_eq!(assessed.new_due_date, "2026-12-10");
        assert_eq!(assessed.total_due_cents, 100_750);

        let mut half_cent = base_input("2026-01-01", "2026-01-02");
        half_cent.principal_cents = 1_825_000;
        half_cent.base_rate_bps = Some(100);
        half_cent.customer_type = CustomerType::Consumer; // 600 bps -> exact 300 cents
        assert_eq!(evaluate_dunning(&half_cent)?.interest_cents, 300);

        half_cent.base_rate_bps = Some(101); // 601 bps -> 300.5 cents -> rounds to 301
        assert_eq!(evaluate_dunning(&half_cent)?.interest_cents, 301);

        let mut overflow = base_input("2026-01-01", "2026-01-02");
        overflow.principal_cents = i64::MAX;
        overflow.dunning_fee_cents = Some(1);
        assert_eq!(
            evaluate_dunning(&overflow),
            Err(DunningError::AmountOverflow)
        );
        Ok(())
    }

    #[test]
    fn rejects_invalid_inputs() {
        let mut empty_inv = base_input("2026-12-01", "2026-12-10");
        empty_inv.invoice_number = "   ".to_string();
        assert_eq!(
            evaluate_dunning(&empty_inv),
            Err(DunningError::EmptyInvoiceNumber)
        );

        let mut bad_cur = base_input("2026-12-01", "2026-12-10");
        bad_cur.currency = "eur".to_string();
        assert_eq!(
            evaluate_dunning(&bad_cur),
            Err(DunningError::InvalidCurrency)
        );

        let mut bad_rate = base_input("2026-12-01", "2026-12-10");
        bad_rate.base_rate_bps = Some(2500);
        assert_eq!(
            evaluate_dunning(&bad_rate),
            Err(DunningError::BaseRateOutOfRange(2500))
        );

        let mut neg_fee = base_input("2026-12-01", "2026-12-10");
        neg_fee.dunning_fee_cents = Some(-1);
        assert_eq!(
            evaluate_dunning(&neg_fee),
            Err(DunningError::NegativeDunningFee)
        );

        let mut bad_principal = base_input("2026-12-01", "2026-12-10");
        bad_principal.principal_cents = 0;
        assert_eq!(
            evaluate_dunning(&bad_principal),
            Err(DunningError::NonPositivePrincipal)
        );
    }

    #[test]
    fn formats_german_money_with_thousands_separators() {
        assert_eq!(format_money_de(0, "EUR"), "0,00 EUR");
        assert_eq!(format_money_de(5, "EUR"), "0,05 EUR");
        assert_eq!(format_money_de(123_456, "EUR"), "1.234,56 EUR");
        assert_eq!(format_money_de(123_456_789, "CHF"), "1.234.567,89 CHF");
    }
}
