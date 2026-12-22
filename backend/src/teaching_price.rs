//! Pure internal-course price calculation.
//!
//! The caller must provide sessions in `(start, stable_id)` order, local day
//! ordinals in the selected IANA zone (end is exclusive), and break windows
//! resolved by a trusted timezone adapter. Each break is a half-open instant
//! interval whose wall-clock endpoints round-trip uniquely, have the same
//! elapsed and wall duration, and lie within one local day/session. This module
//! deliberately does no timezone resolution. The repository handles authorization,
//! version checks, persistence and audit.

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TeachingPriceMode"))]
pub enum Mode {
    PerDay,
    PerHour,
    PerTeachingUnit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TeachingBreakWindow"))]
pub struct BreakWindow {
    pub start_micros: i64,
    pub end_micros: i64,
}

#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TeachingSession"))]
pub struct Session {
    pub start_micros: i64,
    pub end_micros: i64,
    /// Local date of start and local date of `(end - 1 microsecond)`, inclusive.
    pub first_day: i64,
    pub last_day: i64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TeachingPriceInput"))]
pub struct PriceInput<'a> {
    pub mode: Mode,
    pub rate_cents: i64,
    pub sessions: &'a [Session],
    /// Hundredths of teaching units per local day. Explicit units are already
    /// net per day and legacy pause notes are validation-only in this mode.
    pub units_hundredths: Option<i64>,
    pub max_units_hundredths: Option<i64>,
    /// Legacy minute deduction per session. Presence is validated as part of the mode contract.
    pub pause_minutes: Option<u16>,
    /// `Some(nonempty)` uses resolved indexed breaks instead of legacy pauses.
    /// One entry is required per session; at least one entry must contain a window.
    pub breaks: Option<&'a [Vec<BreakWindow>]>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TeachingPriceQuote"))]
pub struct Quote {
    pub total_cents: i64,
    pub quantity_numerator: i128,
    pub quantity_denominator: i128,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TeachingPriceError"))]
pub enum PriceError {
    InvalidInput,
    Overflow,
}

const MICROS_PER_SECOND: i64 = 1_000_000;
const MICROS_PER_MINUTE: i64 = 60 * MICROS_PER_SECOND;

fn checked_add(a: i128, b: i128) -> Result<i128, PriceError> {
    a.checked_add(b).ok_or(PriceError::Overflow)
}

fn checked_mul(a: i128, b: i128) -> Result<i128, PriceError> {
    a.checked_mul(b).ok_or(PriceError::Overflow)
}

pub(crate) fn round_positive_half_up(
    numerator: i128,
    denominator: i128,
) -> Result<i64, PriceError> {
    if numerator < 0 || denominator <= 0 {
        return Err(PriceError::InvalidInput);
    }
    let rounded = checked_add(numerator, denominator / 2)? / denominator;
    i64::try_from(rounded).map_err(|_| PriceError::Overflow)
}

/// Calculate a quote using exact integer arithmetic, rounding once at the end.
pub fn calculate(input: PriceInput<'_>) -> Result<Quote, PriceError> {
    if input.rate_cents <= 0
        || input.rate_cents > 100_000_000
        || input.sessions.is_empty()
        || input.pause_minutes.is_some_and(|p| p > 1439)
        || (input.mode == Mode::PerDay && input.pause_minutes.is_some())
        || input
            .breaks
            .is_some_and(|b| b.is_empty() || !b.iter().any(|session| !session.is_empty()))
        || (input.mode != Mode::PerTeachingUnit
            && (input.units_hundredths.is_some() || input.max_units_hundredths.is_some()))
        || (input.breaks.is_some()
            && (input.mode == Mode::PerDay
                || input.units_hundredths.is_some()
                || input.pause_minutes.is_some()))
        || input
            .units_hundredths
            .is_some_and(|u| !(1..=3200).contains(&u))
        || input
            .max_units_hundredths
            .is_some_and(|u| !(1..=3200).contains(&u))
    {
        return Err(PriceError::InvalidInput);
    }
    let explicit_day_units = input.mode == Mode::PerDay || input.units_hundredths.is_some();
    let quantity;
    let mut denominator: i128 = match input.mode {
        Mode::PerHour => 3600,
        Mode::PerTeachingUnit => 2700,
        Mode::PerDay => 1,
    };

    if explicit_day_units {
        for s in input.sessions {
            validate_session(s, input.pause_minutes.unwrap_or(0), &[])?;
        }
        // Full union of local date ranges, including overlaps and midnight edges.
        let mut ranges: Vec<(i64, i64)> = input
            .sessions
            .iter()
            .map(|s| (s.first_day, s.last_day))
            .collect();
        ranges.sort_unstable();
        let mut unique = 0_i128;
        let mut current: Option<(i64, i64)> = None;
        for (start, end) in ranges {
            current = match current {
                None => Some((start, end)),
                Some((a, b)) if start <= b.saturating_add(1) => Some((a, b.max(end))),
                Some((a, b)) => {
                    unique = checked_add(
                        unique,
                        i128::from(
                            b.checked_sub(a)
                                .and_then(|v| v.checked_add(1))
                                .ok_or(PriceError::Overflow)?,
                        ),
                    )?;
                    Some((start, end))
                }
            };
        }
        if let Some((a, b)) = current {
            unique = checked_add(
                unique,
                i128::from(
                    b.checked_sub(a)
                        .and_then(|v| v.checked_add(1))
                        .ok_or(PriceError::Overflow)?,
                ),
            )?;
        }
        if unique <= 0 {
            return Err(PriceError::InvalidInput);
        }
        let units = input.units_hundredths.unwrap_or(100);
        let daily = input
            .max_units_hundredths
            .map_or(units, |cap| units.min(cap));
        quantity = checked_mul(unique, i128::from(daily))?;
        denominator = 100;
    } else {
        if input
            .breaks
            .is_some_and(|breaks| breaks.len() != input.sessions.len())
        {
            return Err(PriceError::InvalidInput);
        }
        let mut total_duration = 0_i128;
        let mut day_key: Option<i64> = None;
        let mut day_duration = 0_i128;
        let mut previous_start = None;
        for (index, s) in input.sessions.iter().enumerate() {
            if previous_start.is_some_and(|start| start > s.start_micros) {
                return Err(PriceError::InvalidInput);
            }
            previous_start = Some(s.start_micros);
            let windows = input.breaks.map_or(&[][..], |all| all[index].as_slice());
            validate_session(s, input.pause_minutes.unwrap_or(0), windows)?;
            if input.max_units_hundredths.is_some() && s.first_day != s.last_day {
                return Err(PriceError::InvalidInput);
            }
            let mut duration = i128::from(
                s.end_micros
                    .checked_sub(s.start_micros)
                    .ok_or(PriceError::Overflow)?,
            );
            if input.breaks.is_some() {
                if !windows.is_empty() && s.first_day != s.last_day {
                    return Err(PriceError::InvalidInput);
                }
                for b in windows {
                    duration = duration
                        .checked_sub(i128::from(
                            b.end_micros
                                .checked_sub(b.start_micros)
                                .ok_or(PriceError::Overflow)?,
                        ))
                        .ok_or(PriceError::Overflow)?;
                }
            } else {
                duration -=
                    i128::from(input.pause_minutes.unwrap_or(0)) * i128::from(MICROS_PER_MINUTE);
            }
            if duration <= 0 {
                return Err(PriceError::InvalidInput);
            }
            if day_key.is_some_and(|day| day != s.first_day) {
                total_duration = checked_add(
                    total_duration,
                    cap_daily(day_duration, input.max_units_hundredths)?,
                )?;
                day_duration = 0;
            }
            day_key = Some(s.first_day);
            day_duration = checked_add(day_duration, duration)?;
        }
        if day_key.is_some() {
            total_duration = checked_add(
                total_duration,
                cap_daily(day_duration, input.max_units_hundredths)?,
            )?;
        }
        quantity = total_duration;
        denominator = checked_mul(denominator, i128::from(MICROS_PER_SECOND))?;
    }
    let total_cents = round_positive_half_up(
        checked_mul(quantity, i128::from(input.rate_cents))?,
        denominator,
    )?;
    if !(1..=100_000_000).contains(&total_cents) {
        return Err(PriceError::InvalidInput);
    }
    Ok(Quote {
        total_cents,
        quantity_numerator: quantity,
        quantity_denominator: denominator,
    })
}

fn cap_daily(duration: i128, cap_hundredths: Option<i64>) -> Result<i128, PriceError> {
    match cap_hundredths {
        Some(cap) => {
            let cap_micros = checked_mul(checked_mul(i128::from(cap), 2700)?, 10_000)?;
            Ok(duration.min(cap_micros))
        }
        None => Ok(duration),
    }
}

fn validate_session(
    s: &Session,
    pause_minutes: u16,
    breaks: &[BreakWindow],
) -> Result<(), PriceError> {
    if s.start_micros >= s.end_micros || s.first_day > s.last_day || breaks.len() > 12 {
        return Err(PriceError::InvalidInput);
    }
    let elapsed = s
        .end_micros
        .checked_sub(s.start_micros)
        .ok_or(PriceError::Overflow)?;
    if i128::from(elapsed) <= i128::from(pause_minutes) * i128::from(MICROS_PER_MINUTE) {
        return Err(PriceError::InvalidInput);
    }
    let mut stop = s.start_micros;
    for b in breaks {
        if b.start_micros < stop || b.start_micros >= b.end_micros || b.end_micros > s.end_micros {
            return Err(PriceError::InvalidInput);
        }
        stop = b.end_micros;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(start: i64, end: i64, day: i64) -> Session {
        Session {
            start_micros: start,
            end_micros: end,
            first_day: day,
            last_day: day,
        }
    }

    #[test]
    fn two_half_cents_round_only_after_summing() {
        let sessions = [
            session(0, 1_800_000_000, 1),
            session(1_800_000_000, 3_600_000_000, 1),
        ];
        let quote = calculate(PriceInput {
            mode: Mode::PerHour,
            rate_cents: 1,
            sessions: &sessions,
            units_hundredths: None,
            max_units_hundredths: None,
            pause_minutes: None,
            breaks: None,
        })
        .unwrap();
        assert_eq!(quote.total_cents, 1);
        assert_eq!(quote.quantity_numerator, quote.quantity_denominator);
    }

    #[test]
    fn explicit_daily_units_validate_legacy_pause_without_deducting_again() {
        let sessions = [
            session(0, 3_600_000_000, 1),
            session(3_600_000_000, 7_200_000_000, 1),
        ];
        let input = PriceInput {
            mode: Mode::PerTeachingUnit,
            rate_cents: 3500,
            sessions: &sessions,
            units_hundredths: Some(150),
            max_units_hundredths: None,
            pause_minutes: Some(15),
            breaks: None,
        };
        let quote = calculate(input).unwrap();
        assert_eq!(quote.total_cents, 5250);
        assert_eq!(quote.quantity_numerator * 2, quote.quantity_denominator * 3);
        assert!(matches!(
            calculate(PriceInput {
                pause_minutes: Some(60),
                ..input
            }),
            Err(PriceError::InvalidInput)
        ));
    }

    #[test]
    fn exact_half_cent_rounds_up_once() {
        let s = [session(0, 1_350_000_000, 1)];
        let q = calculate(PriceInput {
            mode: Mode::PerTeachingUnit,
            rate_cents: 1,
            sessions: &s,
            units_hundredths: None,
            max_units_hundredths: None,
            pause_minutes: None,
            breaks: None,
        })
        .unwrap();
        assert_eq!(q.total_cents, 1);
    }

    #[test]
    fn midnight_spanning_local_day_union_is_inclusive() {
        let mut s = session(0, 2 * MICROS_PER_SECOND, 10);
        s.last_day = 11;
        let q = calculate(PriceInput {
            mode: Mode::PerDay,
            rate_cents: 100,
            sessions: &[s],
            units_hundredths: None,
            max_units_hundredths: None,
            pause_minutes: None,
            breaks: None,
        })
        .unwrap();
        assert_eq!(q.total_cents, 200);
    }

    #[test]
    fn overlapping_day_ranges_union_and_daily_cap() {
        let mut a = session(0, 1, 1);
        a.last_day = 2;
        let mut b = session(0, 1, 2);
        b.last_day = 3;
        let q = calculate(PriceInput {
            mode: Mode::PerTeachingUnit,
            rate_cents: 1000,
            sessions: &[a, b],
            units_hundredths: Some(200),
            max_units_hundredths: Some(100),
            pause_minutes: None,
            breaks: None,
        })
        .unwrap();
        assert_eq!(q.total_cents, 3000);
    }

    #[test]
    fn malformed_break_order_is_rejected() {
        let s = session(0, 100 * MICROS_PER_SECOND, 1);
        let windows = [vec![
            BreakWindow {
                start_micros: 50_000_000,
                end_micros: 60_000_000,
            },
            BreakWindow {
                start_micros: 55_000_000,
                end_micros: 70_000_000,
            },
        ]];
        assert!(matches!(
            calculate(PriceInput {
                mode: Mode::PerHour,
                rate_cents: 100,
                sessions: &[s],
                units_hundredths: None,
                max_units_hundredths: None,
                pause_minutes: None,
                breaks: Some(&windows)
            }),
            Err(PriceError::InvalidInput)
        ));
    }

    #[test]
    fn malformed_subtraction_and_money_overflow_are_rejected() {
        let s = [session(i64::MIN, i64::MAX, 1)];
        assert!(
            calculate(PriceInput {
                mode: Mode::PerHour,
                rate_cents: 100,
                sessions: &s,
                units_hundredths: None,
                max_units_hundredths: None,
                pause_minutes: None,
                breaks: None
            })
            .is_err()
        );
    }

    #[test]
    fn partial_break_vector_prices_110_minutes_and_transition_caps_flush() {
        let sessions = [
            session(0, 3600 * MICROS_PER_SECOND, 7),
            session(4000 * MICROS_PER_SECOND, 7600 * MICROS_PER_SECOND, 7),
        ];
        let breaks = [
            vec![BreakWindow {
                start_micros: 600 * MICROS_PER_SECOND,
                end_micros: 1200 * MICROS_PER_SECOND,
            }],
            vec![],
        ];
        let q = calculate(PriceInput {
            mode: Mode::PerHour,
            rate_cents: 100,
            sessions: &sessions,
            units_hundredths: None,
            max_units_hundredths: None,
            pause_minutes: None,
            breaks: Some(&breaks),
        })
        .unwrap();
        assert_eq!(q.total_cents, 183);

        let transitions = [
            session(0, 3600 * MICROS_PER_SECOND, 1),
            session(4000 * MICROS_PER_SECOND, 7600 * MICROS_PER_SECOND, 2),
            session(8000 * MICROS_PER_SECOND, 11_600 * MICROS_PER_SECOND, 1),
        ];
        let q = calculate(PriceInput {
            mode: Mode::PerTeachingUnit,
            rate_cents: 100,
            sessions: &transitions,
            units_hundredths: None,
            max_units_hundredths: Some(100),
            pause_minutes: None,
            breaks: None,
        })
        .unwrap();
        assert_eq!(q.total_cents, 300);
    }

    #[test]
    fn per_day_rejects_even_zero_pause_presence_and_day_range_overflow() {
        let s = [session(0, MICROS_PER_SECOND, 1)];
        assert!(
            calculate(PriceInput {
                mode: Mode::PerDay,
                rate_cents: 100,
                sessions: &s,
                units_hundredths: None,
                max_units_hundredths: None,
                pause_minutes: Some(0),
                breaks: None
            })
            .is_err()
        );
        let mut wide = session(0, MICROS_PER_SECOND, i64::MIN);
        wide.last_day = i64::MAX;
        assert!(matches!(
            calculate(PriceInput {
                mode: Mode::PerDay,
                rate_cents: 100,
                sessions: &[wide],
                units_hundredths: None,
                max_units_hundredths: None,
                pause_minutes: None,
                breaks: None
            }),
            Err(PriceError::Overflow)
        ));
    }
}
