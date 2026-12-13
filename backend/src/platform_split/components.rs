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
        if !(0..=MAX).contains(&self.customer) || !(0..=self.customer).contains(&self.lecturer) {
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
