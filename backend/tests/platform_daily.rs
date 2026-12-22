//! Preserve all seven schedules and 206 budgets from the daily split parity
//! matrix. The expected digest covers independent PostgreSQL 17 decimal and
//! timezone reference values in scenario, rate unit and budget order.
#![cfg(feature = "finance-db")]
use jiff::{Timestamp, tz::TimeZone};
use luminovia_backend::{
    platform_split::{Budget, RateUnit, Schedule},
    teaching_price::{PriceError, Session},
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[test]
fn daily_rates_match_the_reference_matrix() {
    let mut schedules = BTreeMap::<_, Vec<Session>>::new();
    for (name, zone, start, end) in [
        (
            "spring",
            "Europe/Berlin",
            "2027-03-28T01:00:00+01:00",
            "2027-03-28T04:00:00+02:00",
        ),
        (
            "fall",
            "Europe/Berlin",
            "2027-10-31T01:00:00+02:00",
            "2027-10-31T04:00:00+01:00",
        ),
        (
            "same_day",
            "Europe/Berlin",
            "2027-06-11T08:00:00+02:00",
            "2027-06-11T12:00:00+02:00",
        ),
        (
            "same_day",
            "Europe/Berlin",
            "2027-06-11T13:00:00+02:00",
            "2027-06-11T16:00:00+02:00",
        ),
        (
            "midnight",
            "America/New_York",
            "2027-03-14T22:00:00-04:00",
            "2027-03-15T00:00:00-04:00",
        ),
        (
            "overnight",
            "Asia/Kolkata",
            "2027-05-01T23:00+05:30:00",
            "2027-05-02T00:00:00.000001+05:30:00",
        ),
        (
            "gaps",
            "Europe/Berlin",
            "2027-03-26T20:00:00+01:00",
            "2027-03-28T12:00:00+02:00",
        ),
        (
            "gaps",
            "Europe/Berlin",
            "2027-03-28T13:00:00+02:00",
            "2027-03-28T14:00:00+02:00",
        ),
        (
            "gaps",
            "Europe/Berlin",
            "2027-04-04T10:00:00+02:00",
            "2027-04-04T11:00:00+02:00",
        ),
        (
            "rounding",
            "UTC",
            "2027-06-11T08:00:00+00:00",
            "2027-06-11T08:16:00+00:00",
        ),
    ] {
        let zone = TimeZone::get(zone).unwrap();
        let start = start.parse::<Timestamp>().unwrap();
        let end = end.parse::<Timestamp>().unwrap();
        let ordinal = |time| {
            jiff::civil::date(1970, 1, 1)
                .duration_until(zone.to_datetime(time).date())
                .as_secs()
                / 86400
        };
        schedules.entry(name).or_default().push(Session {
            start_micros: start.as_microsecond(),
            end_micros: end.as_microsecond(),
            first_day: ordinal(start),
            last_day: ordinal(Timestamp::from_microsecond(end.as_microsecond() - 1).unwrap()),
        });
    }
    let mut budgets = vec![
        (3, 8, 4),
        (25, 15, 1),
        (1, 2, 1),
        (4000, 40000, 5000),
        (300, 1500, 0),
        (500, 4000, 4000),
    ];
    budgets.extend((1..=200).map(|n| {
        (
            1 + n * 7919 % 1_000_000,
            1 + n * 1523 % 5_000_000,
            n * 173 % 50_000,
        )
    }));
    budgets.sort_unstable();
    let mut checksum = Sha256::new();
    let mut count = 0;
    let mut invalid = 0;
    for (name, slots) in schedules {
        let schedule = Schedule::from_sessions(&slots).unwrap();
        for unit in [
            RateUnit::Course,
            RateUnit::Day,
            RateUnit::Hour,
            RateUnit::TeachingUnit,
        ] {
            for &(rate, total, daily) in &budgets {
                count += 1;
                match (Budget { rate, total }).daily(daily, unit, schedule) {
                    Ok(split) => {
                        assert_eq!(split.lecturer.total + split.platform_total, total, "{name}");
                        checksum.update(format!(
                            "{} {} {} {}\n",
                            split.lecturer.rate,
                            split.lecturer.total,
                            split.platform_total,
                            split.platform_basis_points
                        ));
                    }
                    Err(PriceError::InvalidInput) => {
                        invalid += 1;
                        checksum.update(b"invalid\n");
                    }
                    Err(_) => panic!("unexpected arithmetic failure for {name}"),
                }
            }
        }
    }
    assert_eq!((count, invalid), (5768, 16));
    assert_eq!(
        luminovia_backend::hex::encode_lower(&checksum.finalize()),
        "750f4e488e5d335ba294469c431989d25a4309a3d9ba9e57e0d4a0a1dd68a7b2"
    );
}
