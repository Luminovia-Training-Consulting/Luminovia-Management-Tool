//! Confirmed commitments and posted payments share an authenticated snapshot.
//! The first active slot anchors each claim. Only the earliest claim for an
//! internal job receives its revenue, even across a reporting boundary.
mod pipeline;
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError,
    period::{midnight, stamp},
    records::cents,
};
use crate::{
    dashboard::money,
    forecast_wire::{Forecast, Projection},
};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde_json::{Value, json};
use sqlx::{Row, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet, HashSet};

const ACCESS: &str = "select authorized, a.gross, a.time_zone
 from private.dashboard_reader cross join private.analytics_actor a";
// The date index narrows candidates only. Compare the first active slot
// across the full assignment before loading any amendment or amount.
pub(super) const SCHEDULE: &str =
    "select claim_id::text,starts_at::text from private.forecast_active_sessions
 where claim_id in (select claim_id from private.forecast_active_sessions
 where starts_at >= $1::text::timestamptz and starts_at < $2::text::timestamptz)";
pub(super) const VERSIONS: &str = "select claim_id::text,version from private.forecast_versions_v2
 where claim_id=any($1::text[]::uuid[]) limit $2";
pub(super) const CLAIMS: &str =
    "select job_id::text,f.claim_id::text,course_run_id::text,company_internal,
 currency,total_amount::text,revised_total,gross_total_amount::text,internal_amount::text,internal_fee
 from private.forecast_base_v2 f
 join unnest($1::text[]::uuid[],$2::integer[]) picked(id,rev) on picked.id=f.claim_id
 left join private.forecast_terms m on m.claim_id=f.claim_id and m.version=picked.rev
 where picked.rev is null or m.version is not null limit $3";
const PAYMENTS: &str =
    "select paid_at::text,currency,amount::text from private.forecast_payment_inputs
 where paid_at >= $1::text::timestamptz and paid_at < $2::text::timestamptz limit $3";

#[derive(Default)]
struct Month {
    pipeline: pipeline::Pipeline,
    cost: i64,
    priced: i64,
    gross: i64,
    paid: i64,
    confirmed: usize,
    internal: usize,
    unpriced: usize,
    unknown: usize,
}
fn add(total: &mut i64, value: i64) -> Result<(), ReadError> {
    *total = total.checked_add(value).ok_or(ReadError::Invalid)?;
    Ok(())
}
fn number(n: i64) -> Result<Value, ReadError> {
    money(n).map(Value::Number).map_err(|_| ReadError::Invalid)
}
fn local(value: &str, zone: &TimeZone) -> Result<Date, ReadError> {
    Ok(zone.to_datetime(stamp(value)?).date())
}
fn boundary(date: &str, zone: &TimeZone) -> Result<String, ReadError> {
    Ok(midnight(date.parse().map_err(|_| ReadError::Invalid)?, zone)?.to_string())
}
impl InvoiceRepository {
    pub async fn forecast(
        &self,
        session: InvoiceSession,
        args: Forecast,
    ) -> Result<Vec<u8>, ReadError> {
        let mut tx = self.scoped(&session, true, "/rpc/finance_forecast").await?;
        let (allowed, gross, name): (bool, bool, String) =
            sqlx::query_as(ACCESS).fetch_one(&mut *tx).await?;
        if !allowed {
            return Err(ReadError::Denied);
        }
        let zone = TimeZone::get(&name).map_err(|_| ReadError::Invalid)?;
        let (from, until, projection, _) = args.period();
        let start = boundary(from, &zone)?;
        let end = boundary(until, &zone)?;
        let lower = start.parse::<Timestamp>().map_err(|_| ReadError::Invalid)?;
        let upper = end.parse::<Timestamp>().map_err(|_| ReadError::Invalid)?;
        let query = |sql| {
            sqlx::query(sql)
                .bind(&start)
                .bind(&end)
                .bind(MAX_PAYMENTS as i64 + 1)
        };
        let mut starts =
            super::period::claim_starts(&mut tx, sqlx::query(SCHEDULE).bind(&start).bind(&end))
                .await?;
        starts.retain(|_, at| *at >= lower && *at < upper);
        if starts.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        let versions = super::amendments::reduce(
            &mut tx,
            sqlx::query(VERSIONS)
                .bind(starts.keys().map(String::as_str).collect::<Vec<_>>())
                .bind(MAX_PAYMENTS as i64 + 1),
            MAX_PAYMENTS,
        )
        .await?;
        if versions.len() != starts.len() {
            return Err(ReadError::Invalid);
        }
        let (keys, numbers): (Vec<_>, Vec<_>) = versions.into_iter().unzip();
        let claims = sqlx::query(CLAIMS)
            .bind(&keys)
            .bind(numbers)
            .bind(MAX_PAYMENTS as i64 + 1)
            .fetch_all(&mut *tx)
            .await?;
        if claims.len() != keys.len() {
            return Err(ReadError::Invalid);
        }
        if claims.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        super::revenue::validate_claims(&claims)?;
        // Resolve cross-period ownership only for jobs actually reported.
        // Old unrelated assignments must not exhaust the reporting limit.
        let anchors = if gross {
            super::revenue::Anchors::load(&mut tx, &claims).await?
        } else {
            Default::default()
        };
        let payments = if projection.payments() {
            query(PAYMENTS).fetch_all(&mut *tx).await?
        } else {
            vec![]
        };
        if payments.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        let offers = if projection == Projection::Full {
            pipeline::Inputs::read(&mut tx, lower, upper, gross).await?
        } else {
            pipeline::Inputs::default()
        };
        tx.commit().await?;
        tokio::task::spawn_blocking(move || {
            project(
                args,
                name,
                zone,
                gross,
                (claims, anchors, starts),
                payments,
                offers,
            )
        })
        .await
        .map_err(|_| ReadError::Unavailable)?
    }
}
fn project(
    args: Forecast,
    name: String,
    zone: TimeZone,
    gross: bool,
    (claims, anchors, starts): (
        Vec<PgRow>,
        super::revenue::Anchors,
        std::collections::HashMap<String, Timestamp>,
    ),
    payments: Vec<PgRow>,
    offers: pipeline::Inputs,
) -> Result<Vec<u8>, ReadError> {
    let (from, until, projection, probability) = args.period();
    let browser = projection.browser();
    let start = from.parse::<Date>().map_err(|_| ReadError::Invalid)?;
    let end = until.parse::<Date>().map_err(|_| ReadError::Invalid)?;
    let mut totals = BTreeMap::<(Date, String), Month>::new();
    let mut currencies = BTreeSet::<String>::new();
    let mut courses = HashSet::with_capacity(claims.len());
    let mut assignments = 0;
    for row in claims {
        let internal: bool = row.try_get("company_internal")?;
        let job: &str = row.try_get("job_id")?;
        let claim: &str = row.try_get("claim_id")?;
        let anchor = anchors.owns(job, claim);
        let day = zone
            .to_datetime(*starts.get(claim).ok_or(ReadError::Invalid)?)
            .date();
        if day < start {
            continue;
        }
        let run: Option<&str> = row.try_get("course_run_id")?;
        courses.insert((run.is_some(), run.unwrap_or(job).to_owned()));
        assignments += 1;
        let currency: String = row.try_get("currency")?;
        let m = totals.entry((day.first_of_month(), currency)).or_default();
        let cost = if internal {
            // Internal-course fees live on the revenue calculation. Older
            // rows without a fee use zero; never count the claim amount too.
            cents(
                row.try_get::<Option<&str>, _>("internal_fee")?
                    .unwrap_or("0"),
            )?
        } else {
            cents(match row.try_get::<Option<&str>, _>("revised_total")? {
                Some(total) => total,
                None => row.try_get("total_amount")?,
            })?
        };
        add(&mut m.cost, cost)?;
        m.confirmed += 1;
        m.internal += usize::from(internal);
        if gross {
            let mut price = row.try_get::<Option<&str>, _>("gross_total_amount")?;
            if internal && price.is_none() {
                price = super::revenue::internal_revenue(anchor, row.try_get("internal_amount")?);
            }
            if let Some(price) = price {
                add(&mut m.gross, cents(price)?)?;
                add(&mut m.priced, cost)?;
            } else {
                m.unpriced += usize::from(internal && anchor == Some(true));
                m.unknown += usize::from(!internal);
            }
        }
    }
    for row in payments {
        let currency: String = row.try_get("currency")?;
        let day = local(row.try_get("paid_at")?, &zone)?;
        let m = totals.entry((day.first_of_month(), currency)).or_default();
        add(&mut m.paid, cents(row.try_get("amount")?)?)?;
    }
    offers.apply(&mut totals, &zone, start, end)?;
    currencies.extend(totals.keys().map(|(_, currency)| currency.clone()));
    let mut rows = vec![];
    let mut day = start.first_of_month();
    while day < end && !currencies.is_empty() {
        for currency in &currencies {
            if rows.len() >= 56 {
                return Err(ReadError::TooLarge);
            }
            let m = totals.remove(&(day, currency.clone())).unwrap_or_default();
            rows.push(m.report(day, currency, probability, gross, browser)?);
        }
        if day == end.first_of_month() {
            break;
        }
        day = day
            .last_of_month()
            .tomorrow()
            .map_err(|_| ReadError::Invalid)?;
    }
    serde_json::to_vec(&json!({
        "from": from,
        "until": until,
        "time_zone": name,
        "gross_authorized": gross,
        "pipeline_probability": probability,
        "payment_basis": "lecturer_invoice_payment_records",
        "months": rows,
        "confirmed_course_count": courses.len(),
        "confirmed_assignment_count": assignments
    }))
    .map_err(|_| ReadError::Invalid)
}

impl Month {
    fn report(
        &self,
        day: Date,
        currency: &str,
        probability: f64,
        gross: bool,
        browser: bool,
    ) -> Result<Value, ReadError> {
        let (cost, revenue, margin) = self.pipeline.weighted(probability)?;
        let mut row = json!({
            "month": day.to_string(),
            "currency": currency,
            "confirmed_count": self.confirmed,
            "internal_count": self.internal,
            "unpriced_internal_count": gross.then_some(self.unpriced),
            "unknown_gross_claims": gross.then_some(self.unknown),
            "accepted_lecturer_cost": number(self.cost)?,
            "accepted_gross_known": gross.then(|| number(self.gross)).transpose()?,
            "accepted_margin_known": if gross && !browser {Some(number(self.gross.checked_sub(self.priced).ok_or(ReadError::Invalid)?)?)} else {None},
            "pipeline_cost_unknown_positions": self.pipeline.unknown_cost,
            "pipeline_lecturer_cost_known": cost.map(number).transpose()?,
            "pipeline_gross_known": gross.then_some(number(revenue)?),
            "pipeline_margin_known": gross.then_some(number(margin)?),
            "pipeline_margin_unknown_positions": gross.then_some(self.pipeline.unknown_margin),
            "lecturer_invoice_payments": number(self.paid)?
        });
        if browser {
            row["priced_lecturer_cost"] = json!(gross.then(|| number(self.priced)).transpose()?);
        }
        Ok(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_priced_costs_reduce_known_margin_and_restricted_views_hide_revenue() {
        let day = "2028-01-01".parse::<Date>().unwrap();
        let m = Month {
            cost: 20000,
            gross: 10001,
            priced: 11002,
            confirmed: 2,
            unknown: 1,
            ..Default::default()
        };
        for (gross, browser) in [(true, false), (true, true), (false, false), (false, true)] {
            let row = m.report(day, "EUR", 0.0, gross, browser).unwrap();
            assert_eq!(row["accepted_lecturer_cost"].as_f64(), Some(200.0));
            assert_eq!(row["confirmed_count"], 2);
            assert_eq!(
                row["accepted_gross_known"].as_f64(),
                gross.then_some(100.01)
            );
            assert_eq!(
                row["accepted_margin_known"].as_f64(),
                (gross && !browser).then_some(-10.01)
            );
            assert_eq!(row.get("priced_lecturer_cost").is_some(), browser);
            assert_eq!(
                row["priced_lecturer_cost"].as_f64(),
                (gross && browser).then_some(110.02)
            );
        }
    }

    #[test]
    fn berlin_boundaries_span_short_and_long_days() {
        let zone = TimeZone::get("Europe/Berlin").unwrap();
        let start = |date| {
            boundary(date, &zone)
                .unwrap()
                .parse::<Timestamp>()
                .unwrap()
                .as_second()
        };
        assert_eq!(start("2027-03-29") - start("2027-03-28"), 23 * 3600);
        assert_eq!(start("2027-11-01") - start("2027-10-31"), 25 * 3600);
    }
}
