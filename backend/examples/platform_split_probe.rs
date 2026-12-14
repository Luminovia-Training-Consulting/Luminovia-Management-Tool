//! Compare synthetic, cent-valued reference rows from the isolated PostgreSQL fixture.
//! Legacy fixed rows use: rate total platform expected_rate expected_total expected_platform expected_bps.
//! Daily rows include the unit and timezone-resolved sessions (see scripts/testing/fixtures/legacy/platform_split_daily.sql).
use luminovia_backend::platform_split::{Budget, RateUnit, Schedule, Split};
use luminovia_backend::teaching_price::{PriceError, Session};
use std::io::{self, BufRead};

fn number(text: &str) -> i64 {
    text.parse().expect("signed integer")
}

fn expected(fields: &[&str]) -> Result<Split, PriceError> {
    match fields {
        ["invalid"] => Err(PriceError::InvalidInput),
        [rate, total, share, bps] => Ok(Split {
            lecturer: Budget {
                rate: number(rate),
                total: number(total),
            },
            platform_total: number(share),
            platform_basis_points: bps.parse().expect("valid percentage"),
        }),
        _ => panic!("invalid reference split"),
    }
}

fn main() {
    let (mut fixed, mut daily) = (0, 0);
    for line in io::stdin().lock().lines() {
        let line = line.expect("fixture read");
        let fields: Vec<_> = line.split_whitespace().collect();
        let (actual, reference) = match fields.as_slice() {
            [rate, total, platform, _, _, _, _] => {
                fixed += 1;
                (
                    Budget {
                        rate: number(rate),
                        total: number(total),
                    }
                    .fixed(number(platform)),
                    expected(&fields[3..]),
                )
            }
            [_, unit, rate, total, per_day, rest @ ..] => {
                let mode = match *unit {
                    "fixed_total" => RateUnit::Course,
                    "per_day" => RateUnit::Day,
                    "per_hour" => RateUnit::Hour,
                    "per_teaching_unit" => RateUnit::TeachingUnit,
                    _ => panic!("invalid rate unit"),
                };
                let (reference, windows) = rest.split_at(if rest[0] == "invalid" { 1 } else { 4 });
                let (slots, remainder) = windows.as_chunks::<4>();
                assert!(
                    remainder.is_empty() && !slots.is_empty(),
                    "incomplete schedule"
                );
                let sessions: Vec<_> = slots
                    .iter()
                    .map(|[start, end, first, last]| Session {
                        start_micros: number(start),
                        end_micros: number(end),
                        first_day: number(first),
                        last_day: number(last),
                    })
                    .collect();
                let schedule = Schedule::from_sessions(&sessions).expect("valid fixture schedule");
                daily += 1;
                (
                    Budget {
                        rate: number(rate),
                        total: number(total),
                    }
                    .daily(number(per_day), mode, schedule),
                    expected(reference),
                )
            }
            _ => panic!("invalid fixture row"),
        };
        assert_eq!(actual, reference, "row {}: {line}", fixed + daily);
    }
    assert!(fixed + daily > 0, "empty reference");
    if fixed > 0 {
        println!("{fixed} fixed splits matched");
    }
    if daily > 0 {
        println!("{daily} daily splits matched");
    }
}
