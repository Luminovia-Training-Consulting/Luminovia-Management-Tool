//! Weight totals after grouping. Submitted requests and published offers round separately.
use super::{Date, MAX_PAYMENTS, Month, ReadError, TimeZone, Timestamp, add, cents, local};
use crate::{invoice_repository::commission::daily, platform_split::Budget};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeMap, HashMap};

const OFFERS: &str = "select job_id::text,capacity::bigint,currency,rate_unit::text,total_amount::text,
 time_zone,starts_at::text,pricing_mode,offer_rate::text,offer_total::text,fixed::text,daily::text,
 platform_percent_override::text,regular_percent::text from private.forecast_offer_inputs
 where starts_at >= $1::text::timestamptz and starts_at < $2::text::timestamptz
 and starts_at > $3::text::timestamptz and (claim_deadline is null or claim_deadline > $3::text::timestamptz)
 limit $4";
const REQUESTS: &str =
    "select currency,amount,sessions::text from private.forecast_request_inputs limit $1";
const SLOTS: &str =
    "select job_id::text,starts_at::text,ends_at::text from private.forecast_schedule
 where job_id=any($1::text[]::uuid[]) limit $2";
const FILLED: &str = "select job_id::text from private.forecast_positions where job_id=any($1::text[]::uuid[]) limit $2";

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
    offers: Vec<(PgRow, i64)>,
    slots: Vec<(String, String, String)>,
    requests: Vec<PgRow>,
}
fn bounded<T>(v: Vec<T>) -> Result<Vec<T>, ReadError> {
    if v.len() > MAX_PAYMENTS {
        Err(ReadError::TooLarge)
    } else {
        Ok(v)
    }
}
impl Inputs {
    pub async fn read(
        tx: &mut PgConnection,
        start: &str,
        end: &str,
        gross: bool,
    ) -> Result<Self, ReadError> {
        let limit = MAX_PAYMENTS as i64 + 1;
        let now = Timestamp::now();
        let offers = bounded(
            sqlx::query(OFFERS)
                .bind(start)
                .bind(end)
                .bind(now.to_string())
                .bind(limit)
                .fetch_all(&mut *tx)
                .await?,
        )?;
        let ids = offers
            .iter()
            .map(|row| row.try_get::<&str, _>("job_id"))
            .collect::<Result<Vec<_>, _>>()?;
        let mut taken = HashMap::<String, i64>::new();
        if !ids.is_empty() {
            let positions = bounded(
                sqlx::query_scalar::<_, String>(FILLED)
                    .bind(ids)
                    .bind(limit)
                    .fetch_all(&mut *tx)
                    .await?,
            )?;
            for id in positions {
                *taken.entry(id).or_default() += 1;
            }
        }
        // Confirmed jobs can remain published. Ignore them before reading
        // sessions so their schedules cannot exhaust the projection limit.
        let mut available = Vec::with_capacity(offers.len());
        let mut daily_ids = Vec::new();
        for row in offers {
            let id: &str = row.try_get("job_id")?;
            let vacancies = row
                .try_get::<i64, _>("capacity")?
                .checked_sub(taken.get(id).copied().unwrap_or_default())
                .ok_or(ReadError::Invalid)?;
            if vacancies <= 0 {
                continue;
            }
            if row.try_get::<Option<&str>, _>("daily")?.is_some()
                && row.try_get::<Option<&str>, _>("fixed")?.is_none()
            {
                daily_ids.push(id.to_owned());
            }
            available.push((row, vacancies));
        }
        let slots = if daily_ids.is_empty() {
            vec![]
        } else {
            bounded(
                sqlx::query_as(SLOTS)
                    .bind(daily_ids)
                    .bind(limit)
                    .fetch_all(&mut *tx)
                    .await?,
            )?
        };
        let requests = if gross {
            bounded(
                sqlx::query(REQUESTS)
                    .bind(limit)
                    .fetch_all(&mut *tx)
                    .await?,
            )?
        } else {
            vec![]
        };
        Ok(Self {
            now,
            offers: available,
            slots,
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
        let mut schedules = HashMap::<String, Vec<_>>::new();
        for (job, start, end) in self.slots {
            schedules.entry(job).or_default().push((start, end));
        }
        for (row, slots) in self.offers {
            let id: &str = row.try_get("job_id")?;
            let month = local(row.try_get("starts_at")?, zone)?.first_of_month();
            let p = &mut totals
                .entry((month, row.try_get("currency")?))
                .or_default()
                .pipeline;
            let text = |key: &str| row.try_get::<Option<&str>, _>(key);
            let amount = |key: &str| text(key)?.map(cents).transpose();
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
                    schedules.get(id).map(Vec::as_slice).unwrap_or_default(),
                )?;
                (
                    split.map(|s| s.lecturer.total),
                    split.map(|s| s.platform_total),
                )
            } else if text("platform_percent_override")?.is_some() {
                let fee = scale(
                    price()?,
                    cents(row.try_get("regular_percent")?)?.into(),
                    10000,
                )?;
                (Some(fee), Some(price()? - fee))
            } else {
                let mode = text("pricing_mode")?;
                let cost = amount("total_amount")?;
                (
                    if mode == Some("role_split") {
                        None
                    } else {
                        cost
                    },
                    if mode == Some("legacy") {
                        gross.zip(cost).map(|(g, c)| g - c)
                    } else {
                        None
                    },
                )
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
                if let Some(amount) = row.try_get::<Option<&str>, _>("amount")? {
                    add(&mut p.requests, cents(amount)?)?
                }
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
impl Pipeline {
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
