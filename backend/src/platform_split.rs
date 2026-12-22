//! Read-only split calculation for ordinary commissioned courses. The caller
//! supplies an authorised, consistent snapshot, never browser-supplied prices.
//! All money is in cents of one currency. No floats or implicit currency conversion.
pub mod components {
    //! Commercial add-ons from one authorised course snapshot. Only the repository
    //! resolves time zones, physical attendance, and stable session IDs to indices.
    //! Rates and results are cents in the base currency.
    use super::{Decimal, PriceError, Schedule, Session, round_positive_half_up};
    use PriceError::{InvalidInput, Overflow};

    const MAX: i64 = 999_999_999_999;

    pub struct Slot {
        pub time: Session,
        pub physical: bool,
        pub unpaid_minutes: u32,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum Basis {
        Once,
        Course,
        Session,
        Day,
        Hour,
        Unit,
        PhysicalDay,
        PhysicalSession,
        /// Kilometres or agreed quantity, scaled by 1000.
        Thousandths(u32),
        Nights(u32),
    }

    #[derive(Clone, Copy)]
    pub enum Allocation {
        PassThrough,
        Commission,
        Lecturer(i64),
        Platform(i64),
    }

    pub struct Component<'a> {
        pub basis: Basis,
        pub customer_rate: i64,
        pub allocation: Allocation,
        pub on_site: bool,
        pub overrides: &'a [(usize, i64)],
    }

    #[derive(Debug, PartialEq, Eq, Clone, Copy)]
    pub struct Amounts {
        pub customer: i64,
        pub lecturer: i64,
    }

    impl Amounts {
        pub fn platform(self) -> i64 {
            self.customer - self.lecturer
        }

        fn validate(self) -> Result<Self, PriceError> {
            if !(0..=MAX).contains(&self.customer) || !(0..=self.customer).contains(&self.lecturer)
            {
                return Err(InvalidInput);
            }
            Ok(self)
        }
    }

    #[derive(Debug)]
    pub struct Quote {
        pub lines: Vec<Amounts>,
        pub total: Amounts,
        /// Quantities for presentation only, rounded after pricing.
        pub millionths: Vec<i64>,
        pub teaching_days: i128,
        pub physical_days: i128,
        pub paid_micros: i128,
    }

    fn price(q: Decimal, cents: i64) -> Result<i64, PriceError> {
        if !(0..=MAX).contains(&cents) {
            return Err(InvalidInput);
        }
        round_positive_half_up(
            q.0.checked_mul(i128::from(cents)).ok_or(Overflow)?,
            10i128.checked_pow(q.1).ok_or(Overflow)?,
        )
    }

    fn minutes(slots: &[Slot]) -> Result<Decimal, PriceError> {
        let mut total = Decimal(0, 0);
        for slot in slots {
            if slot
                .time
                .last_day
                .checked_sub(slot.time.first_day)
                .ok_or(Overflow)?
                > 366
            {
                return Err(InvalidInput);
            }
            let duration = slot
                .time
                .end_micros
                .checked_sub(slot.time.start_micros)
                .ok_or(Overflow)?;
            let pause = i128::from(slot.unpaid_minutes);
            if pause > 999_999 || pause * 60_000_000 > i128::from(duration) {
                return Err(InvalidInput);
            }
            let part = Decimal(i128::from(duration), 6).divide(Decimal(60, 0))?;
            let scale = total.1.max(part.1);
            let align = |n: Decimal| n.0.checked_mul(10i128.pow(scale - n.1)).ok_or(Overflow);
            total = Decimal(
                align(total)?
                    .checked_add(align(part)?)
                    .ok_or(Overflow)?
                    .checked_sub(align(Decimal(pause, 0))?)
                    .ok_or(Overflow)?,
                scale,
            );
        }
        Ok(total)
    }

    pub fn calculate(
        base: Amounts,
        capacity: u32,
        unit_minutes: u16,
        slots: &[Slot],
        components: &[Component<'_>],
    ) -> Result<Quote, PriceError> {
        let mut total = base.validate()?;
        if capacity == 0
            || !(1..=1440).contains(&unit_minutes)
            || components.len() > 24
            || components.iter().filter(|c| c.on_site).count() > 1
        {
            return Err(InvalidInput);
        }
        let dates = |physical_only: bool| -> Result<i128, PriceError> {
            let times: Vec<_> = slots
                .iter()
                .filter(|s| !physical_only || s.physical)
                .map(|s| s.time.clone())
                .collect();
            if times.is_empty() {
                return Ok(0);
            }
            Ok(i128::from(Schedule::from_sessions(&times)?.teaching_days))
        };
        let days = dates(false)?;
        let physical_days = dates(true)?;
        let physical = slots.iter().filter(|s| s.physical).count() as i128;
        let paid = minutes(slots)?;
        let units = |length: i128| {
            if paid.0 == 0 {
                Ok(Decimal(0, 0))
            } else {
                paid.divide(Decimal(length, 0))
            }
        };
        let mut lines = Vec::with_capacity(components.len());
        let mut millionths = Vec::with_capacity(components.len());
        let paid_micros = slots
            .iter()
            .map(|s| {
                i128::from(s.time.end_micros)
                    - i128::from(s.time.start_micros)
                    - i128::from(s.unpaid_minutes) * 60_000_000
            })
            .sum();
        for c in components {
            use Basis::*;
            if c.on_site && !matches!(c.basis, Once | PhysicalDay | PhysicalSession) {
                return Err(InvalidInput);
            }
            let q = match c.basis {
                Once if c.on_site && physical == 0 => Decimal(0, 0),
                Once => Decimal(1, 0),
                Course if capacity == 1 => Decimal(1, 0),
                Session => Decimal(slots.len() as i128, 0),
                Day => Decimal(days, 0),
                PhysicalDay => Decimal(physical_days, 0),
                PhysicalSession => Decimal(physical, 0),
                Hour => units(60)?,
                Unit => units(i128::from(unit_minutes))?,
                Thousandths(n @ 1..=100_000_000) => Decimal(i128::from(n), 3),
                Nights(n @ 1..=100_000) => Decimal(i128::from(n), 0),
                _ => return Err(InvalidInput),
            };
            let mut customer = price(q, c.customer_rate)?;
            if !c.overrides.is_empty() {
                if !c.on_site
                    || c.basis != PhysicalSession
                    || !matches!(
                        c.allocation,
                        Allocation::Commission | Allocation::PassThrough
                    )
                {
                    return Err(InvalidInput);
                }
                let mut seen = std::collections::BTreeSet::new();
                for &(index, rate) in c.overrides {
                    if !slots.get(index).is_some_and(|s| s.physical)
                        || !seen.insert(index)
                        || !(0..=MAX).contains(&rate)
                    {
                        return Err(InvalidInput);
                    }
                    customer = customer
                        .checked_add(rate - c.customer_rate)
                        .ok_or(Overflow)?;
                }
            }
            if customer > MAX {
                return Err(InvalidInput);
            }
            let lecturer = match c.allocation {
                Allocation::PassThrough => customer,
                Allocation::Commission if base.customer == 0 => 0,
                Allocation::Commission => round_positive_half_up(
                    i128::from(customer) * i128::from(base.lecturer),
                    i128::from(base.customer),
                )?,
                Allocation::Lecturer(rate) if rate <= c.customer_rate => price(q, rate)?,
                Allocation::Platform(rate) if rate <= c.customer_rate => customer - price(q, rate)?,
                _ => return Err(InvalidInput),
            };
            let amounts = Amounts { customer, lecturer }.validate()?;
            total = Amounts {
                customer: total.customer + customer,
                lecturer: total.lecturer + lecturer,
            }
            .validate()?;
            let display = if q.1 > 6 {
                round_positive_half_up(q.0, 10i128.checked_pow(q.1 - 6).ok_or(Overflow)?)?
            } else {
                q.0.checked_mul(10i128.pow(6 - q.1))
                    .and_then(|v| i64::try_from(v).ok())
                    .ok_or(Overflow)?
            };
            millionths.push(display);
            lines.push(amounts);
        }
        Ok(Quote {
            lines,
            total,
            millionths,
            teaching_days: days,
            physical_days,
            paid_micros,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        const BASE: Amounts = Amounts {
            customer: 300_000,
            lecturer: 200_000,
        };
        fn slot(start: i64, physical: bool) -> Slot {
            Slot {
                time: Session {
                    start_micros: start * 60_000_000,
                    end_micros: (start + 60) * 60_000_000,
                    first_day: 1,
                    last_day: 1,
                },
                physical,
                unpaid_minutes: 15,
            }
        }
        fn line(basis: Basis, customer_rate: i64, allocation: Allocation) -> Component<'static> {
            Component {
                basis,
                customer_rate,
                allocation,
                on_site: false,
                overrides: &[],
            }
        }
        #[test]
        fn net_time_and_date_union_do_not_multiply_the_base() {
            let slots = [slot(0, true), slot(90, false)];
            let lines = [
                line(Basis::Day, 1000, Allocation::PassThrough),
                line(Basis::Hour, 1000, Allocation::Commission),
                line(Basis::Unit, 1000, Allocation::Platform(400)),
                line(Basis::PhysicalDay, 500, Allocation::Lecturer(300)),
                line(Basis::Session, 200, Allocation::PassThrough),
            ];
            let q = calculate(BASE, 1, 45, &slots, &lines).unwrap();
            assert_eq!(
                q.total,
                Amounts {
                    customer: 305400,
                    lecturer: 203900
                }
            );
            assert_eq!(q.total.platform(), 101500);
            assert_eq!(q.lines.len(), 5);
        }
        #[test]
        fn onsite_overrides_are_unique_and_bound_to_physical_sessions() {
            let slots = [slot(0, true), slot(90, false), slot(180, true)];
            let apply = |rates: &[(usize, i64)]| {
                calculate(
                    BASE,
                    1,
                    45,
                    &slots,
                    &[Component {
                        overrides: rates,
                        on_site: true,
                        ..line(Basis::PhysicalSession, 1000, Allocation::Commission)
                    }],
                )
            };
            assert_eq!(
                apply(&[(2, 500)]).unwrap().lines[0],
                Amounts {
                    customer: 1500,
                    lecturer: 1000
                }
            );
            for rates in [&[(1, 100)][..], &[(0, 100), (0, 200)], &[(9, 100)]] {
                assert!(apply(rates).is_err());
            }
        }
        #[test]
        fn no_onsite_or_paid_minutes_and_zero_lecturer_share() {
            let mut s = slot(0, false);
            s.unpaid_minutes = 60;
            let base = Amounts {
                customer: 550000,
                lecturer: 0,
            };
            let q = calculate(
                base,
                1,
                45,
                &[s],
                &[
                    Component {
                        on_site: true,
                        ..line(Basis::Once, 300, Allocation::PassThrough)
                    },
                    line(Basis::Unit, 5000, Allocation::PassThrough),
                    line(Basis::Nights(2), 5000, Allocation::Commission),
                ],
            )
            .unwrap();
            assert_eq!(
                q.total,
                Amounts {
                    customer: 560000,
                    lecturer: 0
                }
            );
        }
        #[test]
        fn rounds_each_component_before_summing() {
            let lines = [
                line(Basis::Thousandths(500), 1, Allocation::Commission),
                line(Basis::Thousandths(500), 1, Allocation::PassThrough),
            ];
            assert_eq!(
                calculate(
                    Amounts {
                        customer: 0,
                        lecturer: 0
                    },
                    1,
                    45,
                    &[],
                    &lines
                )
                .unwrap()
                .total,
                Amounts {
                    customer: 2,
                    lecturer: 1
                }
            );
        }
        #[test]
        fn rejects_bad_breaks_capacity_rates_and_excess_totals() {
            let mut s = slot(0, false);
            s.unpaid_minutes = 61;
            assert!(calculate(BASE, 1, 45, &[s], &[]).is_err());
            for c in [
                line(Basis::Course, 1, Allocation::Commission),
                line(Basis::Once, 1, Allocation::Platform(2)),
                line(Basis::Nights(1), MAX, Allocation::PassThrough),
            ] {
                assert!(calculate(BASE, 2, 45, &[], &[c]).is_err());
            }
        }
    }
}
use crate::teaching_price::{
    Mode, PriceError, PriceInput, Session, calculate, round_positive_half_up,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PlatformSplitBudget"))]
pub struct Budget {
    pub rate: i64,
    pub total: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PlatformSplit"))]
pub struct Split {
    pub lecturer: Budget,
    pub platform_total: i64,
    pub platform_basis_points: u16,
}

/// The agreed quantity for teaching units is total / rate, not elapsed hours.
#[derive(Clone, Copy)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PlatformRateUnit"))]
pub enum RateUnit {
    #[cfg_attr(feature = "ts-bindings", ts(rename = "fixed_total"))]
    Course,
    #[cfg_attr(feature = "ts-bindings", ts(rename = "per_day"))]
    Day,
    #[cfg_attr(feature = "ts-bindings", ts(rename = "per_hour"))]
    Hour,
    #[cfg_attr(feature = "ts-bindings", ts(rename = "per_teaching_unit"))]
    TeachingUnit,
}

impl RateUnit {
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "fixed_total" => Some(Self::Course),
            "per_day" => Some(Self::Day),
            "per_hour" => Some(Self::Hour),
            "per_teaching_unit" => Some(Self::TeachingUnit),
            _ => None,
        }
    }
}

/// Round the lecturer amount once. The platform receives the exact remainder.
pub fn lecturer_share(gross: i64, basis_points: i64) -> Result<i64, PriceError> {
    if !(0..=10_000).contains(&basis_points) {
        return Err(PriceError::InvalidInput);
    }
    round_positive_half_up(i128::from(gross) * i128::from(basis_points), 10_000)
}

/// Derived from all sessions in a single read. Days are the union of local
/// calendar dates in the course timezone with exclusive session ends.
#[derive(Clone, Copy)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PlatformSplitSchedule"))]
pub struct Schedule {
    pub teaching_days: u32,
    pub elapsed_micros: i64,
}

impl Schedule {
    /// Count occupied dates via the shared day-union calculator, using a
    /// one-cent day value. Elapsed hours use actual instants, including DST.
    pub fn from_sessions(sessions: &[Session]) -> Result<Self, PriceError> {
        let days = calculate(PriceInput {
            mode: Mode::PerDay,
            rate_cents: 1,
            sessions,
            units_hundredths: None,
            max_units_hundredths: None,
            pause_minutes: None,
            breaks: None,
        })?;
        let elapsed_micros = sessions.iter().try_fold(0i64, |sum, s| {
            let duration = s
                .end_micros
                .checked_sub(s.start_micros)
                .ok_or(PriceError::Overflow)?;
            sum.checked_add(duration).ok_or(PriceError::Overflow)
        })?;
        Ok(Self {
            teaching_days: u32::try_from(days.total_cents).map_err(|_| PriceError::Overflow)?,
            elapsed_micros,
        })
    }
}

// The daily SQL contract divides twice: first to get the quantity,
// then to get the lecturer rate. Cancelling those divisions changes
// half-cent outcomes for recurring quantities (e.g. 8/3 units).
// This is limited to positive values with the stored two-decimal budgets.
#[derive(Clone, Copy)]
struct Decimal(i128, u32);

impl Decimal {
    // PostgreSQL NUMERIC groups four decimal digits around the point.
    fn leading_group(self) -> (i32, i128) {
        let exponent = self.0.ilog10() as i32;
        let weight = (exponent - self.1 as i32).div_euclid(4);
        let shift = self.1 as i32 + weight * 4;
        let factor = 10_i128.pow(shift.unsigned_abs());
        (
            weight,
            if shift < 0 {
                self.0 * factor
            } else {
                self.0 / factor
            },
        )
    }

    fn divide(self, divisor: Self) -> Result<Self, PriceError> {
        if self.0 <= 0 || divisor.0 <= 0 {
            return Err(PriceError::InvalidInput);
        }
        let (lw, ld) = self.leading_group();
        let (rw, rd) = divisor.leading_group();
        let weight = lw - rw - i32::from(ld <= rd);
        // select_div_scale preserves both input scales and at least 16
        // significant digits, using the estimated base-10000 weight.
        let scale = ((16 - weight * 4).max(0) as u32).max(self.1).max(divisor.1);
        let mut quotient = self.0 / divisor.0;
        let mut rest = self.0 % divisor.0;
        // Long division avoids a large temporary numerator.
        for _ in 0..(scale + divisor.1 - self.1) {
            rest = rest.checked_mul(10).ok_or(PriceError::Overflow)?;
            quotient = quotient
                .checked_mul(10)
                .and_then(|n| n.checked_add(rest / divisor.0))
                .ok_or(PriceError::Overflow)?;
            rest %= divisor.0;
        }
        let rounded = quotient
            .checked_add(i128::from(rest >= divisor.0 - rest))
            .ok_or(PriceError::Overflow)?;
        Ok(Self(rounded, scale))
    }

    fn rate(self, cents: i64) -> Result<i64, PriceError> {
        if cents == 0 {
            return Ok(0);
        }
        let result = Self(i128::from(cents), 2).divide(self)?;
        round_positive_half_up(
            result.0,
            10_i128
                .checked_pow(result.1 - 2)
                .ok_or(PriceError::Overflow)?,
        )
    }
}

/// Actual share of a confirmed total, in basis points. The nominal percentage
/// of an offer may differ after rounding or after a fixed fee adjustment.
/// Zero-value internal work has neither an expense nor an earned margin.
pub(crate) fn earned_share(gross: i64, platform: i64) -> Result<u16, PriceError> {
    if !(0..=gross).contains(&platform) {
        return Err(PriceError::InvalidInput);
    }
    if gross == 0 {
        return Ok(0);
    }
    let points = round_positive_half_up(i128::from(platform) * 10_000, i128::from(gross))?;
    u16::try_from(points).map_err(|_| PriceError::Overflow)
}

impl Budget {
    fn split(self, platform: i64, numerator: i64, denominator: i64) -> Result<Split, PriceError> {
        if self.rate <= 0
            || self.total <= 0
            || !(0..=self.total).contains(&platform)
            || numerator <= 0
            || denominator <= 0
        {
            return Err(PriceError::InvalidInput);
        }
        let total = self.total - platform;
        let rate = round_positive_half_up(
            i128::from(total) * i128::from(numerator),
            i128::from(denominator),
        )?;
        Ok(Split {
            lecturer: Budget { rate, total },
            platform_total: platform,
            platform_basis_points: earned_share(self.total, platform)?,
        })
    }

    /// Equivalent to private.fixed_total_platform_split for cent-valued inputs.
    pub fn fixed(self, platform: i64) -> Result<Split, PriceError> {
        self.split(platform, self.rate, self.total)
    }

    /// For non-internal jobs only. Eligibility and authority remain with the caller.
    pub fn daily(
        self,
        per_day: i64,
        unit: RateUnit,
        schedule: Schedule,
    ) -> Result<Split, PriceError> {
        let days = i64::from(schedule.teaching_days);
        if days == 0 || per_day < 0 || schedule.elapsed_micros <= 0 {
            return Err(PriceError::InvalidInput);
        }
        let platform = per_day.checked_mul(days).ok_or(PriceError::Overflow)?;
        self.for_platform_total(platform, unit, schedule)
    }

    /// Convert a per-lecturer day rate to an agreed course total, preserving
    /// the course's rate unit for the displayed quote.
    pub fn lecturer_daily(
        self,
        rate: i64,
        unit: RateUnit,
        schedule: Schedule,
    ) -> Result<Budget, PriceError> {
        if rate < 0 || schedule.teaching_days == 0 || schedule.elapsed_micros <= 0 {
            return Err(PriceError::InvalidInput);
        }
        let total = rate
            .checked_mul(i64::from(schedule.teaching_days))
            .ok_or(PriceError::Overflow)?;
        if total > self.total {
            return Err(PriceError::InvalidInput);
        }
        let quote = self
            .for_platform_total(self.total - total, unit, schedule)?
            .lecturer;
        if quote.rate > self.rate {
            return Err(PriceError::InvalidInput);
        }
        Ok(quote)
    }

    fn for_platform_total(
        self,
        platform: i64,
        unit: RateUnit,
        schedule: Schedule,
    ) -> Result<Split, PriceError> {
        let days = i64::from(schedule.teaching_days);
        let quantity = match unit {
            RateUnit::Course => return self.split(platform, 1, 1),
            RateUnit::Day => return self.split(platform, 1, days),
            RateUnit::Hour => {
                Decimal(i128::from(schedule.elapsed_micros), 6).divide(Decimal(3600, 0))?
            }
            RateUnit::TeachingUnit => {
                Decimal(i128::from(self.total), 2).divide(Decimal(i128::from(self.rate), 2))?
            }
        };
        let mut result = self.split(platform, 1, 1)?;
        result.lecturer.rate = quantity.rate(result.lecturer.total)?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const COURSE: Budget = Budget {
        rate: 550_000,
        total: 550_000,
    };
    const DAYS: Schedule = Schedule {
        teaching_days: 2,
        elapsed_micros: 9_000_000_000,
    };
    #[test]
    fn internal_amount_and_zero_share() {
        let full = COURSE.fixed(550_000).unwrap();
        assert_eq!(full.lecturer, Budget { rate: 0, total: 0 });
        assert_eq!(full.platform_basis_points, 10_000);
        assert_eq!(COURSE.fixed(0).unwrap().lecturer, COURSE);
    }
    #[test]
    fn equivalent_fixed_daily_and_percentage_quotes_agree_to_the_cent() {
        let schedule = Schedule {
            teaching_days: 10,
            elapsed_micros: 180_000_000_000,
        };
        // A 4,000.00 course, including full platform retention and full payout.
        let course = Budget {
            rate: 400_000,
            total: 400_000,
        };
        for (daily, basis_points) in [(0, 0), (25_000, 6_250), (30_000, 7_500), (40_000, 10_000)] {
            let fee = course
                .lecturer_daily(daily, RateUnit::Course, schedule)
                .unwrap();
            let platform = course.total - daily * 10;
            let fixed = course.fixed(platform).unwrap();
            let per_day = course
                .daily(platform / 10, RateUnit::Course, schedule)
                .unwrap();
            assert_eq!(fixed, per_day);
            assert_eq!(fee, fixed.lecturer);
            assert_eq!(
                fee.total,
                lecturer_share(course.total, basis_points).unwrap()
            );
            assert_eq!(fee.total + fixed.platform_total, course.total);
        }
        // A half-cent is rounded only once, on the lecturer side.
        assert_eq!(lecturer_share(101, 5_000), Ok(51));
        assert_eq!(earned_share(101, 50), Ok(4_950));
    }

    #[test]
    fn daily_preserves_exact_total_and_uses_agreed_units() {
        let budget = Budget {
            rate: 4000,
            total: 40000,
        };
        for (unit, rate) in [
            (RateUnit::Course, 30000),
            (RateUnit::Day, 15000),
            (RateUnit::Hour, 12000),
            (RateUnit::TeachingUnit, 3000),
        ] {
            let result = budget.daily(5000, unit, DAYS).unwrap();
            assert_eq!(result.lecturer, Budget { rate, total: 30000 });
            assert_eq!(result.platform_total, 10000);
            assert_eq!(result.platform_basis_points, 2500);
        }
    }
    #[test]
    fn daily_preserves_postgres_intermediate_rounding() {
        let short = Schedule {
            teaching_days: 1,
            elapsed_micros: 960_000_000,
        };
        // 8 / 3 units becomes 2.6666666666666667 before the second division.
        let units = Budget { rate: 3, total: 8 };
        assert_eq!(
            units
                .daily(4, RateUnit::TeachingUnit, short)
                .unwrap()
                .lecturer
                .rate,
            1
        );
        assert_eq!(units.fixed(4).unwrap().lecturer.rate, 2);
        // 16 minutes becomes 0.26666666666666666667 hours.
        let hourly = Budget {
            rate: 25,
            total: 15,
        };
        assert_eq!(
            hourly
                .daily(1, RateUnit::Hour, short)
                .unwrap()
                .lecturer
                .rate,
            52
        );
        assert_eq!(
            hourly.daily(15, RateUnit::Hour, short).unwrap().lecturer,
            Budget { rate: 0, total: 0 }
        );
    }

    #[test]
    fn daily_counts_distinct_local_dates_and_sums_elapsed_instants() {
        let hour = 3_600_000_000;
        let slots = [
            Session {
                start_micros: 0,
                end_micros: 2 * hour,
                first_day: 15,
                last_day: 15,
            },
            Session {
                start_micros: 3 * hour,
                end_micros: 5 * hour,
                first_day: 15,
                last_day: 15,
            },
            Session {
                start_micros: 10 * hour,
                end_micros: 12 * hour,
                first_day: 15,
                last_day: 16,
            },
            Session {
                start_micros: 80 * hour,
                end_micros: 81 * hour,
                first_day: 19,
                last_day: 19,
            },
        ];
        let result = Schedule::from_sessions(&slots).unwrap();
        assert_eq!(result.teaching_days, 3);
        assert_eq!(result.elapsed_micros, 7 * hour);
        assert!(matches!(
            Schedule::from_sessions(&[]),
            Err(PriceError::InvalidInput)
        ));
    }

    #[test]
    fn half_cent_rounds_up_and_invalid_budgets_fail() {
        let tiny = Budget { rate: 1, total: 2 };
        assert_eq!(tiny.fixed(1).unwrap().lecturer.rate, 1);
        for amount in [-1, 3] {
            assert_eq!(tiny.fixed(amount), Err(PriceError::InvalidInput));
        }
        assert_eq!(
            tiny.daily(i64::MAX, RateUnit::Course, DAYS),
            Err(PriceError::Overflow)
        );
        assert_eq!(
            tiny.daily(
                1,
                RateUnit::Day,
                Schedule {
                    teaching_days: 0,
                    ..DAYS
                }
            ),
            Err(PriceError::InvalidInput)
        );
        assert_eq!(
            Budget { rate: 0, total: 2 }.fixed(0),
            Err(PriceError::InvalidInput)
        );
    }
}
