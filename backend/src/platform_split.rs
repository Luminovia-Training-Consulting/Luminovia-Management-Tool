//! Read-only split calculation for ordinary commissioned courses. The caller
//! supplies an authorised, consistent snapshot, never browser-supplied prices.
//! All money is in cents of one currency. No floats or implicit currency conversion.
use crate::teaching_price::{PriceError, round_positive_half_up};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub rate: i64,
    pub total: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Split {
    pub lecturer: Budget,
    pub platform_total: i64,
    pub platform_basis_points: u16,
}

/// The agreed quantity for teaching units is total / rate, not elapsed hours.
#[derive(Clone, Copy)]
pub enum RateUnit {
    Course,
    Day,
    Hour,
    TeachingUnit,
}

/// Derived from all sessions in a single read. Days are the union of local
/// calendar dates in the course timezone with exclusive session ends.
#[derive(Clone, Copy)]
pub struct Schedule {
    pub teaching_days: u32,
    pub elapsed_micros: i64,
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
        let points = round_positive_half_up(i128::from(platform) * 10_000, i128::from(self.total))?;
        Ok(Split {
            lecturer: Budget { rate, total },
            platform_total: platform,
            platform_basis_points: u16::try_from(points).map_err(|_| PriceError::Overflow)?,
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
        match unit {
            RateUnit::Course => self.split(platform, 1, 1),
            RateUnit::Day => self.split(platform, 1, days),
            RateUnit::Hour => self.split(platform, 3_600_000_000, schedule.elapsed_micros),
            RateUnit::TeachingUnit => self.fixed(platform),
        }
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
