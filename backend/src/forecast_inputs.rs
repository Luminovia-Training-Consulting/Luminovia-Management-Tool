//! Finance date bounds and money columns of the workbench's confirmed and
//! payment forecasts.
//!
//! These helpers validate the API-only comparison responses and date bounds.
//! The direct SQLx path reads scoped inputs and builds the monthly report
//! in invoice_repository::forecast, including payments and open positions.

use std::fmt;

/// PostgreSQL date after decoding the signed 32-bit day count. SQL NULL is
/// represented separately by `Option<PgDate>`. The two infinities are valid
/// database dates but never valid endpoints of a finance period.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PgDate(i32);

impl PgDate {
    pub const NEG_INFINITY: Self = Self(i32::MIN);
    pub const POS_INFINITY: Self = Self(i32::MAX);

    /// Accept binary date values relative to 2000-01-01. Match PostgreSQL 17
    /// date_recv, DATE_NOT_FINITE (utils/date.h) and IS_VALID_DATE
    /// (datatype/timestamp.h). Text parsing and time zones belong to adapters.
    pub fn from_binary_days(days: i32) -> Result<Self, PeriodError> {
        const EPOCH_JULIAN: i32 = 2_451_545;
        const DATE_END_JULIAN: i32 = 2_147_483_494;
        match days {
            i32::MIN => Ok(Self::NEG_INFINITY),
            i32::MAX => Ok(Self::POS_INFINITY),
            day if (-EPOCH_JULIAN..DATE_END_JULIAN - EPOCH_JULIAN).contains(&day) => Ok(Self(day)),
            _ => Err(PeriodError::DateOutOfRange),
        }
    }

    /// Reject sentinels and widen before subtracting civil days.
    fn finite_days(self) -> Option<i64> {
        match self {
            Self::NEG_INFINITY | Self::POS_INFINITY => None,
            Self(days) => Some(i64::from(days)),
        }
    }
}

/// Keep binary decoding failures separate from the two SQL helper errors.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PeriodError {
    DateOutOfRange,
    InvalidFinancePeriod,
    InvalidForecastPeriod,
}

impl PeriodError {
    pub const fn sqlstate(self) -> &'static str {
        match self {
            Self::DateOutOfRange => "22008",
            Self::InvalidFinancePeriod | Self::InvalidForecastPeriod => "22023",
        }
    }
}

impl fmt::Display for PeriodError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::DateOutOfRange => "date out of range",
            Self::InvalidFinancePeriod => "Finite exclusive date period up to 93 days required",
            Self::InvalidForecastPeriod => {
                "Finite exclusive forecast period up to 367 days required"
            }
        })
    }
}

impl std::error::Error for PeriodError {}

/// Validate the exclusive upper date before the caller converts either
/// endpoint to a timestamp in the actor's zone. DST does not affect the span.
fn valid_period(from: Option<PgDate>, until: Option<PgDate>, limit: i64) -> bool {
    let (Some(start), Some(end)) = (
        from.and_then(PgDate::finite_days),
        until.and_then(PgDate::finite_days),
    ) else {
        return false;
    };
    (1..=limit).contains(&(end - start))
}

/// Mirrors private.finance_period for timesheets, statements and both control
/// centers. The caller retains its own authorization and scope checks.
pub fn finance_period(from: Option<PgDate>, until: Option<PgDate>) -> Result<(), PeriodError> {
    valid_period(from, until, 93)
        .then_some(())
        .ok_or(PeriodError::InvalidFinancePeriod)
}

/// Only private.finance_forecast_period permits the longer forecast window.
pub fn finance_forecast_period(
    from: Option<PgDate>,
    until: Option<PgDate>,
) -> Result<(), PeriodError> {
    valid_period(from, until, 367)
        .then_some(())
        .ok_or(PeriodError::InvalidForecastPeriod)
}

/// Original currencies supported by the workbench. No exchange rate applies.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Currency {
    Eur,
    Aud,
    Usd,
    Chf,
}

/// Use only the permission returned with this report, never a request flag.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GrossAccess {
    Withheld,
    Authorized,
}

/// Presence of priced_lecturer_cost selects the calculation, even when null.
/// Only an omitted field permits the legacy accepted_margin_known fallback.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum MarginInput {
    PricedLecturerCost(Option<i64>),
    ServerMargin(Option<i64>),
}

/// A validated monthly bucket. Total cost includes fees without known revenue.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct MonthInput<'a> {
    pub month: &'a str,
    pub currency: Currency,
    pub accepted_lecturer_cost_cents: i64,
    pub accepted_gross_known_cents: Option<i64>,
    pub margin_input: MarginInput,
    pub lecturer_invoice_payments_cents: i64,
}

/// The projected row deliberately has no priced-fee subtotal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ForecastMonth<'a> {
    pub month: &'a str,
    pub currency: Currency,
    pub accepted_lecturer_cost_cents: i64,
    pub accepted_gross_known_cents: Option<i64>,
    pub accepted_margin_known_cents: Option<i64>,
    pub lecturer_invoice_payments_cents: i64,
}

/// A missing or unsafe amount suppresses just its own currency and column.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CurrencyTotals {
    pub currency: Currency,
    pub count: usize,
    pub gross_cents: Option<i64>,
    pub margin_cents: Option<i64>,
    pub cost_cents: Option<i64>,
    pub payments_cents: Option<i64>,
}

/// Match the browser's error without exposing any monetary inputs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ForecastError {
    AmountOutOfRange,
}

impl fmt::Display for ForecastError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("forecast_amount_out_of_range")
    }
}

impl std::error::Error for ForecastError {}

/// Preserve Number.isSafeInteger for both signs, including intermediate sums.
const MAX_SAFE_CENTS: i64 = (1_i64 << 53) - 1;

fn safe_cents(value: i64) -> Option<i64> {
    (-MAX_SAFE_CENTS..=MAX_SAFE_CENTS)
        .contains(&value)
        .then_some(value)
}

/// Only fees paired with known income may reduce the known margin.
pub(crate) fn margin(gross: Option<i64>, input: MarginInput) -> Result<Option<i64>, ForecastError> {
    let fees = match input {
        MarginInput::ServerMargin(value) => return Ok(value),
        MarginInput::PricedLecturerCost(value) => value,
    };
    let Some((gross, fees)) = gross.zip(fees) else {
        return Ok(None);
    };
    let gross = safe_cents(gross).ok_or(ForecastError::AmountOutOfRange)?;
    let fees = safe_cents(fees).ok_or(ForecastError::AmountOutOfRange)?;
    gross
        .checked_sub(fees)
        .and_then(safe_cents)
        .map(Some)
        .ok_or(ForecastError::AmountOutOfRange)
}

/// Keep the RPC's row order. Redact before arithmetic so even a range error
/// cannot reveal a withheld gross amount or paired fee.
pub fn browser_forecast<'a>(
    access: GrossAccess,
    months: &[MonthInput<'a>],
) -> Result<Vec<ForecastMonth<'a>>, ForecastError> {
    months
        .iter()
        .map(|row| {
            let (gross, margin) = match access {
                GrossAccess::Withheld => (None, None),
                GrossAccess::Authorized => (
                    row.accepted_gross_known_cents,
                    margin(row.accepted_gross_known_cents, row.margin_input)?,
                ),
            };
            Ok(ForecastMonth {
                month: row.month,
                currency: row.currency,
                accepted_lecturer_cost_cents: row.accepted_lecturer_cost_cents,
                accepted_gross_known_cents: gross,
                accepted_margin_known_cents: margin,
                lecturer_invoice_payments_cents: row.lecturer_invoice_payments_cents,
            })
        })
        .collect()
}

/// Check each input as well as the new total. Later cancellation must not
/// restore a column that already contained an unknown or unsafe amount.
fn add_cents(total: Option<i64>, amount: Option<i64>) -> Option<i64> {
    safe_cents(total?.checked_add(safe_cents(amount?)?)?)
}

/// Summarise repeated currencies in first-seen order, matching forecastTotals.
/// There are at most four currency groups, regardless of report length.
pub fn forecast_totals(months: &[ForecastMonth<'_>]) -> Vec<CurrencyTotals> {
    fn accumulate(group: &mut CurrencyTotals, row: &ForecastMonth<'_>) {
        group.count += 1;
        group.gross_cents = add_cents(group.gross_cents, row.accepted_gross_known_cents);
        group.margin_cents = add_cents(group.margin_cents, row.accepted_margin_known_cents);
        group.cost_cents = add_cents(group.cost_cents, Some(row.accepted_lecturer_cost_cents));
        group.payments_cents = add_cents(
            group.payments_cents,
            Some(row.lecturer_invoice_payments_cents),
        );
    }

    let mut groups: Vec<CurrencyTotals> = Vec::new();
    for row in months {
        if let Some(group) = groups.iter_mut().find(|g| g.currency == row.currency) {
            accumulate(group, row);
        } else {
            let mut group = CurrencyTotals {
                currency: row.currency,
                count: 0,
                gross_cents: Some(0),
                margin_cents: Some(0),
                cost_cents: Some(0),
                payments_cents: Some(0),
            };
            accumulate(&mut group, row);
            groups.push(group);
        }
    }
    groups.retain(|group| group.count > 1);
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Inclusive lower and exclusive upper endpoints straddle the database
    /// epoch. Day 94 belongs only to a forecast, day 368 to neither helper.
    #[test]
    fn finance_and_forecast_use_distinct_exclusive_day_limits() {
        let day = |days| Some(PgDate::from_binary_days(days).unwrap());
        for span in [-1, 0, 1, 92, 93, 94, 366, 367, 368] {
            let from = day(-10);
            let until = day(-10 + span);
            assert_eq!(
                finance_period(from, until).is_ok(),
                (1..=93).contains(&span)
            );
            assert_eq!(
                finance_forecast_period(from, until).is_ok(),
                (1..=367).contains(&span)
            );
        }
    }

    #[test]
    fn null_and_both_infinities_are_invalid_at_either_endpoint() {
        let finite = Some(PgDate::from_binary_days(0).unwrap());
        let negative = PgDate::from_binary_days(i32::MIN).unwrap();
        let positive = PgDate::from_binary_days(i32::MAX).unwrap();
        assert_eq!(negative, PgDate::NEG_INFINITY);
        assert_eq!(positive, PgDate::POS_INFINITY);
        for invalid in [None, Some(negative), Some(positive)] {
            for (from, until) in [(invalid, finite), (finite, invalid), (invalid, invalid)] {
                let short = finance_period(from, until).unwrap_err();
                let long = finance_forecast_period(from, until).unwrap_err();
                assert_eq!(short, PeriodError::InvalidFinancePeriod);
                assert_eq!(long, PeriodError::InvalidForecastPeriod);
                assert_eq!(short.sqlstate(), "22023");
                assert_eq!(long.sqlstate(), "22023");
                assert_eq!(
                    short.to_string(),
                    "Finite exclusive date period up to 93 days required"
                );
                assert_eq!(
                    long.to_string(),
                    "Finite exclusive forecast period up to 367 days required"
                );
            }
        }
    }

    /// Exercise PostgreSQL's date domain directly, including values outside
    /// the narrower timestamp domain used later by some callers.
    #[test]
    fn binary_date_edges_distinguish_invalid_encodings_from_long_spans() {
        let min = -2_451_545;
        let max = 2_145_031_948;
        let day = |days| Some(PgDate::from_binary_days(days).unwrap());
        assert_eq!(finance_period(day(min), day(min + 93)), Ok(()));
        assert_eq!(finance_forecast_period(day(max - 367), day(max)), Ok(()));
        for (start, end) in [(min, max), (max, min)] {
            assert_eq!(
                finance_period(day(start), day(end)),
                Err(PeriodError::InvalidFinancePeriod)
            );
            assert_eq!(
                finance_forecast_period(day(start), day(end)),
                Err(PeriodError::InvalidForecastPeriod)
            );
        }
        for days in [i32::MIN + 1, min - 1, max + 1, i32::MAX - 1] {
            let error = PgDate::from_binary_days(days).unwrap_err();
            assert_eq!(error, PeriodError::DateOutOfRange);
            assert_eq!(error.sqlstate(), "22008");
        }
    }

    /// The workbench fixture has 5,000 EUR in fees, only 2,000 of them priced.
    fn row() -> MonthInput<'static> {
        MonthInput {
            month: "2026-01-01",
            currency: Currency::Eur,
            accepted_lecturer_cost_cents: 500_000,
            accepted_gross_known_cents: Some(300_000),
            margin_input: MarginInput::PricedLecturerCost(Some(200_000)),
            lecturer_invoice_payments_cents: 12_345,
        }
    }

    #[test]
    fn paired_fees_preserve_signed_cents_zero_and_missing_inputs() {
        for (gross, fees, expected) in [
            (Some(300_000), Some(200_000), Some(100_000)),
            (Some(550_000), Some(0), Some(550_000)),
            (Some(116), Some(115), Some(1)),
            (Some(1_000), Some(1_200), Some(-200)),
            (Some(-116), Some(-115), Some(-1)),
            (Some(-100), Some(50), Some(-150)),
            (Some(0), Some(-1), Some(1)),
            (None, Some(0), None),
            (Some(1_000), None, None),
            (None, Some(i64::MAX), None),
            (Some(i64::MIN), None, None),
        ] {
            let input = MonthInput {
                accepted_gross_known_cents: gross,
                margin_input: MarginInput::PricedLecturerCost(fees),
                ..row()
            };
            let result = browser_forecast(GrossAccess::Authorized, &[input]).unwrap();
            assert_eq!(result[0].accepted_gross_known_cents, gross);
            assert_eq!(result[0].accepted_margin_known_cents, expected);
            assert_eq!(result[0].accepted_lecturer_cost_cents, 500_000);
            assert_eq!(result[0].lecturer_invoice_payments_cents, 12_345);
        }
    }

    #[test]
    fn only_omitted_priced_cost_keeps_the_server_margin() {
        assert_eq!(
            margin(None, MarginInput::ServerMargin(Some(-9))),
            Ok(Some(-9))
        );
        assert_eq!(margin(Some(10), MarginInput::ServerMargin(None)), Ok(None));
        assert_eq!(
            margin(Some(10), MarginInput::PricedLecturerCost(None)),
            Ok(None)
        );
    }

    #[test]
    fn withheld_rows_hide_both_margin_sources_before_arithmetic_and_totals() {
        let inputs = [
            MonthInput {
                accepted_gross_known_cents: Some(i64::MIN),
                margin_input: MarginInput::PricedLecturerCost(Some(i64::MAX)),
                ..row()
            },
            MonthInput {
                month: "2026-02-01",
                margin_input: MarginInput::ServerMargin(Some(123)),
                ..row()
            },
        ];
        let rows = browser_forecast(GrossAccess::Withheld, &inputs).unwrap();
        for projected in &rows {
            assert_eq!(projected.accepted_gross_known_cents, None);
            assert_eq!(projected.accepted_margin_known_cents, None);
        }
        assert_eq!(
            forecast_totals(&rows),
            [CurrencyTotals {
                currency: Currency::Eur,
                count: 2,
                gross_cents: None,
                margin_cents: None,
                cost_cents: Some(1_000_000),
                payments_cents: Some(24_690),
            }]
        );
    }

    #[test]
    fn checks_both_operands_and_signed_difference_at_browser_limits() {
        let max = MAX_SAFE_CENTS;
        for sign in [-1, 1] {
            let edge = sign * max;
            assert_eq!(
                margin(Some(edge), MarginInput::PricedLecturerCost(Some(0))),
                Ok(Some(edge))
            );
            for (gross, fees) in [(edge + sign, sign), (sign, edge + sign), (edge, -sign)] {
                let input = MonthInput {
                    accepted_gross_known_cents: Some(gross),
                    margin_input: MarginInput::PricedLecturerCost(Some(fees)),
                    ..row()
                };
                let error = browser_forecast(GrossAccess::Authorized, &[row(), input]).unwrap_err();
                assert_eq!(error, ForecastError::AmountOutOfRange);
                assert_eq!(error.to_string(), "forecast_amount_out_of_range");
            }
        }
    }

    #[test]
    fn totals_keep_first_seen_order_and_omit_singletons() {
        let chf = MonthInput {
            currency: Currency::Chf,
            ..row()
        };
        let february = "2026-02-01";
        let inputs = [
            row(),
            MonthInput {
                accepted_gross_known_cents: None,
                ..chf
            },
            MonthInput {
                month: february,
                ..row()
            },
            MonthInput {
                month: february,
                ..chf
            },
            MonthInput {
                currency: Currency::Usd,
                ..row()
            },
            MonthInput {
                currency: Currency::Aud,
                ..row()
            },
        ];
        let rows = browser_forecast(GrossAccess::Authorized, &inputs).unwrap();
        assert!(forecast_totals(&[]).is_empty());
        assert!(forecast_totals(&rows[..2]).is_empty());
        assert_eq!(rows[2].month, february);
        let eur = CurrencyTotals {
            currency: Currency::Eur,
            count: 2,
            gross_cents: Some(600_000),
            margin_cents: Some(200_000),
            cost_cents: Some(1_000_000),
            payments_cents: Some(24_690),
        };
        assert_eq!(
            forecast_totals(&rows),
            [
                eur,
                CurrencyTotals {
                    currency: Currency::Chf,
                    gross_cents: None,
                    margin_cents: None,
                    ..eur
                }
            ]
        );
    }

    #[test]
    fn unsafe_amount_or_intermediate_total_stays_missing_even_after_cancellation() {
        let max = MAX_SAFE_CENTS;
        let inputs = [
            MonthInput {
                accepted_gross_known_cents: Some(max),
                margin_input: MarginInput::ServerMargin(Some(-max)),
                accepted_lecturer_cost_cents: -1,
                lecturer_invoice_payments_cents: -500,
                ..row()
            },
            MonthInput {
                month: "2026-02-01",
                accepted_gross_known_cents: Some(1),
                margin_input: MarginInput::ServerMargin(Some(-1)),
                accepted_lecturer_cost_cents: max + 1,
                lecturer_invoice_payments_cents: 100,
                ..row()
            },
            MonthInput {
                month: "2026-03-01",
                accepted_gross_known_cents: Some(-1),
                margin_input: MarginInput::ServerMargin(Some(1)),
                accepted_lecturer_cost_cents: 0,
                lecturer_invoice_payments_cents: 300,
                ..row()
            },
        ];
        let rows = browser_forecast(GrossAccess::Authorized, &inputs).unwrap();
        assert_eq!(
            forecast_totals(&rows),
            [CurrencyTotals {
                currency: Currency::Eur,
                count: 3,
                gross_cents: None,
                margin_cents: None,
                cost_cents: None,
                payments_cents: Some(-100),
            }]
        );
    }
}
