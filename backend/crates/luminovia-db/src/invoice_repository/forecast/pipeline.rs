//! Weight totals after grouping. Submitted requests and published offers round separately.
use super::{Date, Month, ReadError, TimeZone, Timestamp, add, cents};
use crate::invoice_repository::{commission::daily, vacancies};
use luminovia_domain::platform_split::{Budget, lecturer_share};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, HashMap};

#[derive(Default)]
pub(super) struct Pipeline {
    cost: i64,
    gross: i64,
    margin: i64,
    requests: i64,
    pub unknown_cost: i64,
    pub unknown_margin: i64,
}
#[derive(Default)]
pub(super) struct Inputs {
    now: Timestamp,
    offers: Vec<vacancies::Offer>,
    schedules: HashMap<String, Vec<(String, String)>>,
    requests: Vec<PgRow>,
}
impl Inputs {
    pub async fn read(
        tx: &mut PgConnection,
        start: Timestamp,
        end: Timestamp,
        gross: bool,
    ) -> Result<Self, ReadError> {
        let now = Timestamp::now();
        let offers = super::dao::offers(tx, start, end, now).await?;
        // Confirmed jobs can remain published. Ignore them before reading
        // sessions so their schedules cannot exhaust the projection limit.
        let mut schedules = HashMap::<String, Vec<(String, String)>>::new();
        for offer in &offers {
            let row = &offer.row;
            let id: &str = row.try_get("job_id")?;
            if row.try_get::<Option<&str>, _>("daily")?.is_some()
                && row.try_get::<Option<&str>, _>("fixed")?.is_none()
            {
                schedules.insert(id.to_owned(), Vec::new());
            }
        }
        if !schedules.is_empty() {
            let ids = schedules.keys().cloned().collect();
            super::dao::schedules(tx, ids, |slot| {
                let key: &str = slot.try_get(0)?;
                schedules
                    .get_mut(key)
                    .ok_or(ReadError::Invalid)?
                    .push((slot.try_get(1)?, slot.try_get(2)?));
                Ok(())
            })
            .await?;
        }
        let requests = if gross {
            super::dao::requests(tx).await?
        } else {
            vec![]
        };
        Ok(Self {
            now,
            offers,
            schedules,
            requests,
        })
    }
    pub fn apply(
        self,
        totals: &mut BTreeMap<(Date, String), Month>,
        zone: &TimeZone,
        start: Date,
        end: Date,
    ) -> Result<(), ReadError> {
        for vacancies::Offer {
            row,
            start: at,
            free: slots,
        } in self.offers
        {
            let id: &str = row.try_get("job_id")?;
            let month = zone.to_datetime(at).date().first_of_month();
            let p = &mut totals
                .entry((month, row.try_get("currency")?))
                .or_default()
                .pipeline;
            let text = |key: &str| row.try_get::<Option<&str>, _>(key);
            let amount = |key: &str| text(key)?.map(cents).transpose();
            if row.try_get::<bool, _>("company_internal")? {
                p.internal(
                    slots,
                    row.try_get("capacity")?,
                    amount("internal_amount")?,
                    amount("internal_fee")?,
                )?;
                continue;
            }
            let gross = amount("offer_total")?;
            let price = || gross.ok_or(ReadError::Invalid);
            let (cost, margin) = if let Some(fixed) = amount("fixed")? {
                let split = Budget {
                    rate: cents(row.try_get("offer_rate")?)?,
                    total: price()?,
                }
                .fixed(fixed)
                .map_err(|_| ReadError::Invalid)?;
                (Some(split.lecturer.total), Some(split.platform_total))
            } else if text("daily")?.is_some() {
                let split = daily(
                    &row,
                    self.schedules
                        .get(id)
                        .map(Vec::as_slice)
                        .unwrap_or_default(),
                )?;
                (
                    split.map(|s| s.lecturer.total),
                    split.map(|s| s.platform_total),
                )
            } else if text("pricing_mode")? == Some("role_split")
                || text("platform_percent_override")?.is_some()
            {
                role_split(
                    gross,
                    amount("regular_percent")?,
                    amount("senior_percent")?,
                    text("platform_percent_override")?.is_some(),
                )?
            } else {
                let cost = amount("total_amount")?;
                let margin = if text("pricing_mode")? == Some("legacy") {
                    gross.zip(cost).map(|(g, c)| g - c)
                } else {
                    None
                };
                (cost, margin)
            };
            let extend = |value: i64| value.checked_mul(slots).ok_or(ReadError::Invalid);
            if let Some(cost) = cost {
                add(&mut p.cost, extend(cost)?)?
            } else {
                add(&mut p.unknown_cost, slots)?
            }
            if let Some(margin) = margin {
                add(&mut p.margin, extend(margin)?)?
            } else {
                add(&mut p.unknown_margin, slots)?
            }
            if let Some(gross) = gross {
                add(&mut p.gross, extend(gross)?)?
            }
        }
        for row in self.requests {
            let first = first_session(row.try_get("sessions")?)?;
            let Some(stamp) = first.filter(|s| *s > self.now) else {
                continue;
            };
            let day = zone.to_datetime(stamp).date();
            if day >= start && day < end {
                let p = &mut totals
                    .entry((day.first_of_month(), row.try_get("currency")?))
                    .or_default()
                    .pipeline;
                p.request(
                    row.try_get::<Option<&str>, _>("amount")?
                        .map(cents)
                        .transpose()?,
                )?;
            }
        }
        Ok(())
    }
}
// A request only contributes to the month of its earliest session.
// Keep a single timestamp and validate the rest of the array as it
// arrives, including out-of-order sessions and malformed trailing input.
fn first_session(json: &str) -> Result<Option<Timestamp>, ReadError> {
    use serde::de::{Deserializer, Error, SeqAccess, Visitor};
    #[derive(serde::Deserialize)]
    struct Slot<'a> {
        #[serde(borrow)]
        starts_at: std::borrow::Cow<'a, str>,
    }
    struct Earliest;
    impl<'de> Visitor<'de> for Earliest {
        type Value = Option<Timestamp>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an array of course sessions")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut first = None;
            while let Some(slot) = seq.next_element::<Slot<'de>>()? {
                let stamp = slot
                    .starts_at
                    .parse::<Timestamp>()
                    .map_err(A::Error::custom)?;
                first = Some(first.map_or(stamp, |t: Timestamp| t.min(stamp)));
            }
            Ok(first)
        }
    }
    let mut de = serde_json::Deserializer::from_str(json);
    let first = de
        .deserialize_seq(Earliest)
        .map_err(|_| ReadError::Invalid)?;
    de.end().map_err(|_| ReadError::Invalid)?;
    Ok(first)
}
fn scale(value: i64, n: i128, d: i128) -> Result<i64, ReadError> {
    let product = i128::from(value).checked_mul(n).ok_or(ReadError::Invalid)?;
    (product
        .checked_add(product.signum() * (d / 2))
        .ok_or(ReadError::Invalid)?
        / d)
        .try_into()
        .map_err(|_| ReadError::Invalid)
}
// An explicit offer overrides account defaults. Without one, a role-independent
// estimate is possible only when the quoted rates for both roles agree.
fn role_split(
    gross: Option<i64>,
    regular: Option<i64>,
    senior: Option<i64>,
    overridden: bool,
) -> Result<(Option<i64>, Option<i64>), ReadError> {
    let Some((total, rate)) = gross.zip(regular) else {
        return Ok((None, None));
    };
    if !overridden && senior != Some(rate) {
        return Ok((None, None));
    }
    let fee = lecturer_share(total, rate).map_err(|_| ReadError::Invalid)?;
    Ok((
        Some(fee),
        Some(total.checked_sub(fee).ok_or(ReadError::Invalid)?),
    ))
}

impl Pipeline {
    fn request(&mut self, gross: Option<i64>) -> Result<(), ReadError> {
        if let Some(amount) = gross {
            add(&mut self.requests, amount)?;
        }
        // No fee is agreed on a submitted request. Never imply a zero fee or a
        // known zero margin merely because the customer supplied a budget.
        add(&mut self.unknown_cost, 1)?;
        add(&mut self.unknown_margin, 1)
    }
    fn internal(
        &mut self,
        free: i64,
        capacity: i64,
        gross: Option<i64>,
        fee: Option<i64>,
    ) -> Result<(), ReadError> {
        // Internal prices belong to the job as a whole. A confirmed position
        // already owns that price, including when it starts outside this window.
        if free < capacity {
            return Ok(());
        }
        if let Some(amount) = gross {
            let cost = fee.unwrap_or(0);
            add(&mut self.cost, cost)?;
            add(&mut self.gross, amount)?;
            add(
                &mut self.margin,
                amount.checked_sub(cost).ok_or(ReadError::Invalid)?,
            )?;
        } else {
            add(&mut self.unknown_margin, free)?;
            add(&mut self.unknown_cost, free)?;
        }
        Ok(())
    }

    pub fn weighted(&self, probability: f64) -> Result<(Option<i64>, i64, i64), ReadError> {
        let decimal = probability.to_string();
        let digits = decimal.split_once('.').map_or(0, |(_, frac)| frac.len());
        let n = decimal
            .replace('.', "")
            .parse::<i128>()
            .map_err(|_| ReadError::Invalid)?;
        let weight = |v| {
            if digits > 37 {
                Ok(0)
            } else {
                scale(v, n, 10i128.pow(digits as u32))
            }
        };
        let mut gross = weight(self.gross)?;
        add(&mut gross, weight(self.requests)?)?;
        Ok((
            (self.unknown_cost == 0).then_some(weight(self.cost)?),
            gross,
            weight(self.margin)?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn common_role_rates_use_exact_rounding_without_guessing_a_role() {
        assert_eq!(
            role_split(Some(10001), Some(5000), Some(5000), false).unwrap(),
            (Some(5001), Some(5000))
        );
        assert_eq!(
            role_split(Some(550000), Some(0), Some(0), false).unwrap(),
            (Some(0), Some(550000))
        );
        assert_eq!(
            role_split(Some(400000), Some(5000), Some(6000), false).unwrap(),
            (None, None)
        );
        assert_eq!(
            role_split(Some(400000), Some(5000), None, true).unwrap(),
            (Some(200000), Some(200000))
        );
    }
    #[test]
    fn internal_price_is_not_multiplied_by_capacity_or_repeated_after_acceptance() {
        let mut p = Pipeline::default();
        p.internal(2, 2, Some(550000), Some(0)).unwrap();
        p.internal(1, 2, Some(550000), Some(0)).unwrap();
        p.internal(1, 1, Some(400000), Some(250000)).unwrap();
        assert_eq!(p.weighted(1.0).unwrap(), (Some(250000), 950000, 700000));
        p.internal(1, 1, None, None).unwrap();
        assert_eq!((p.unknown_cost, p.unknown_margin), (1, 1));
        assert_eq!(p.weighted(1.0).unwrap(), (None, 950000, 700000));
    }
    #[test]
    fn submitted_budgets_are_not_predicted_profit() {
        let mut p = Pipeline::default();
        p.request(Some(946000)).unwrap();
        assert_eq!((p.unknown_cost, p.unknown_margin), (1, 1));
        assert_eq!(p.weighted(1.0).unwrap(), (None, 946000, 0));
    }
    #[test]
    fn weight_after_grouping_with_independent_request_rounding() {
        let p = Pipeline {
            cost: 3,
            gross: 1,
            requests: 1,
            margin: -1,
            ..Default::default()
        };
        assert_eq!(p.weighted(0.5).unwrap(), (Some(2), 2, -1));
        assert_eq!(p.weighted(0.0).unwrap(), (Some(0), 0, 0));
        assert_eq!(p.weighted(1.0).unwrap(), (Some(3), 2, -1));
    }

    #[test]
    fn unknown_positions_keep_cost_unknown_and_known_revenue_visible() {
        let p = Pipeline {
            cost: 155,
            gross: 505,
            unknown_cost: 1,
            ..Default::default()
        };
        assert_eq!(p.weighted(0.1).unwrap(), (None, 51, 0));
        assert_eq!(p.weighted(1e-40).unwrap(), (None, 0, 0));
    }
}
