//! Resolve an offer from stored terms, schedule and one candidate's policy.
use super::{super::commission::window, *};
use crate::platform_split::{Budget, RateUnit, Schedule};
use jiff::tz::TimeZone;

pub(in crate::invoice_repository) struct Offer<'a> {
    row: &'a PgRow,
    plan: Option<Value>,
    slots: Vec<Value>,
    unit: RateUnit,
    schedule: Schedule,
}
fn cash(row: &PgRow, key: &str) -> Result<Option<i64>> {
    row.try_get::<Option<&str>, _>(key)?.map(cents).transpose()
}
fn schedule_terms(
    row: &PgRow,
    times: &[(jiff::Timestamp, jiff::Timestamp)],
) -> Result<(RateUnit, Schedule)> {
    let zone = TimeZone::get(text(row, "time_zone")?).map_err(|_| INVALID)?;
    let sessions = times
        .iter()
        .map(|&(start, end)| window(&zone, start, end))
        .collect::<Result<Vec<_>>>()?;
    let schedule = Schedule::from_sessions(&sessions).map_err(|_| INVALID)?;
    let unit = RateUnit::from_code(text(row, "rate_unit")?).ok_or(INVALID)?;
    Ok((unit, schedule))
}

// A basis-point approximation of a fixed share can shift the payout by
// several cents. Use the same exact amounts as the acceptance path.
pub(super) fn preview_net(
    row: &PgRow,
    times: &[(jiff::Timestamp, jiff::Timestamp)],
    gross: i64,
) -> Result<Option<i64>> {
    let budget = Budget {
        rate: cents(text(row, "gross_amount")?)?,
        total: gross,
    };
    if let Some(total) = cash(row, "platform_share_fixed_total")? {
        return Ok(budget.fixed(total).ok().map(|s| s.lecturer.total));
    }
    if let Some(rate) = cash(row, "platform_share_per_teaching_day")? {
        if times.is_empty() {
            return Ok(None);
        }
        let (unit, schedule) = schedule_terms(row, times)?;
        return Ok(budget
            .daily(rate, unit, schedule)
            .ok()
            .map(|s| s.lecturer.total));
    }
    let percent = cash(row, "regular_percent")?.unwrap_or(5000);
    crate::platform_split::lecturer_share(gross, percent)
        .map(Some)
        .map_err(|_| INVALID)
}

impl<'a> Offer<'a> {
    pub(in crate::invoice_repository) fn from_times(
        row: &'a PgRow,
        rows: &[PgRow],
        times: &[(jiff::Timestamp, jiff::Timestamp)],
    ) -> Result<Self> {
        if rows.len() != times.len() {
            return Err(INVALID);
        }
        let (unit, schedule) = schedule_terms(row, times)?;
        let plan = row
            .try_get::<Option<&str>, _>("training_components")?
            .map(parse)
            .transpose()?;
        let slots = if plan.is_some() {
            format_slots(rows, text(row, "delivery_type")? == "onsite")?
        } else {
            vec![]
        };
        Ok(Self {
            row,
            plan,
            slots,
            unit,
            schedule,
        })
    }
    fn base(&self, person: &PgRow) -> Result<Option<Budget>> {
        let row = self.row;
        if row.try_get::<Option<&str>, _>("pricing_mode")? != Some("role_split") {
            return Ok(Some(Budget {
                rate: cents(text(row, "amount")?)?,
                total: cents(text(row, "total_amount")?)?,
            }));
        }
        let budget = Budget {
            rate: cents(text(row, "gross_amount")?)?,
            total: cents(text(row, "gross_total_amount")?)?,
        };
        if let Some(total) = cash(row, "platform_share_fixed_total")? {
            return Ok(budget.fixed(total).ok().map(|s| s.lecturer));
        }
        if let Some(rate) = cash(row, "platform_share_per_teaching_day")? {
            return Ok(budget
                .daily(rate, self.unit, self.schedule)
                .ok()
                .map(|s| s.lecturer));
        }
        let percent = if cash(row, "platform_percent_override")?.is_some() {
            cash(row, "regular_percent")?
        } else {
            match person.try_get::<Option<&str>, _>("mode")? {
                None => Some(
                    cash(
                        row,
                        if person.try_get("senior")? {
                            "senior_percent"
                        } else {
                            "regular_percent"
                        },
                    )?
                    .unwrap_or(5000),
                ),
                Some("percent") => cash(person, "percent")?,
                Some("daily") => {
                    if text(person, "currency")? != text(row, "currency")? {
                        return Ok(None);
                    }
                    return Ok(budget
                        .lecturer_daily(
                            cents(text(person, "daily_rate")?)?,
                            self.unit,
                            self.schedule,
                        )
                        .ok());
                }
                _ => return Err(INVALID),
            }
        };
        percent
            .map(|p| edit::percent_split(budget, p).map(|split| split.lecturer))
            .transpose()
    }
    pub(in crate::invoice_repository) fn for_teacher(
        &self,
        person: &PgRow,
    ) -> Result<Option<Budget>> {
        Ok(self.resolved(person)?.map(|(net, _)| net))
    }
    pub(in crate::invoice_repository) fn resolved(
        &self,
        person: &PgRow,
    ) -> Result<Option<(Budget, Option<Value>)>> {
        let mut calculation = None;
        let Some(mut net) = self.base(person)? else {
            return Ok(None);
        };
        if let Some(plan) = &self.plan {
            let row = self.row;
            let terms = components::Terms {
                gross: i128::from(cents(text(row, "gross_total_amount")?)?),
                net: net.total.into(),
                slots: &self.slots,
                zone: text(row, "time_zone")?,
                capacity: row.try_get("capacity")?,
                currency: text(row, "currency")?,
            };
            match components::calculate(&terms, plan) {
                Ok(Some(detail)) => {
                    net.total = cents(&detail["lecturer_total"].to_string())?;
                    calculation = Some(detail);
                    if matches!(self.unit, RateUnit::Course) {
                        net.rate = net.total
                    }
                }
                Ok(None) => {}
                Err(ReadError::BadRequest | ReadError::Invalid) => return Ok(None),
                Err(e) => return Err(e),
            }
        }
        Ok(Some((net, calculation)))
    }
}
