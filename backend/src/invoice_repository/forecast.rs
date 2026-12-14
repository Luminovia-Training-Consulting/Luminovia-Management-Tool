//! Confirmed commitments and posted payments share an authenticated snapshot.
//! The first active slot anchors each claim. Only the earliest claim for an
//! internal job receives its revenue, even across a reporting boundary.
mod pipeline;
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError,
    records::{cents, instant},
};
use crate::{dashboard::money, forecast_wire::Forecast};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde_json::{Value, json};
use sqlx::{Row, postgres::PgRow};
use std::collections::{BTreeMap, BTreeSet, HashSet};

const ACCESS: &str = "select authorized, exists(select from private.reader_grants where permission='finance.gross.read'), p.time_zone
 from private.dashboard_reader cross join public.profiles p where p.id=auth.uid()";
const CLAIMS: &str = "select job_id::text,claim_id::text,course_run_id::text,company_internal,
 currency,total_amount::text,revised_total,starts_at::text,gross_total_amount::text,internal_amount::text
 from private.forecast_claim_inputs f where f.starts_at < $2::text::timestamptz
 and f.starts_at >= $1::text::timestamptz
 order by f.starts_at, f.claim_id limit $3";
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
fn local(stamp: &str, zone: &TimeZone) -> Result<Date, ReadError> {
    Ok(zone
        .to_datetime(
            instant(stamp)?
                .parse::<Timestamp>()
                .map_err(|_| ReadError::Invalid)?,
        )
        .date())
}
fn boundary(date: &str, zone: &TimeZone) -> Result<String, ReadError> {
    date.parse::<Date>()
        .and_then(|d| zone.to_ambiguous_timestamp(d.at(0, 0, 0, 0)).later())
        .map(|z| z.to_string())
        .map_err(|_| ReadError::Invalid)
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
        let query = |sql| {
            sqlx::query(sql)
                .bind(&start)
                .bind(&end)
                .bind(MAX_PAYMENTS as i64 + 1)
        };
        let claims = query(CLAIMS).fetch_all(&mut *tx).await?;
        if claims.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        // Resolve cross-period ownership only for jobs actually reported.
        // Old unrelated assignments must not exhaust the reporting limit.
        let anchors = if gross {
            super::staff::anchors(&mut tx, &claims, MAX_PAYMENTS as i64 + 1).await?
        } else {
            Default::default()
        };
        let payments = if matches!(projection, "browser_payments" | "full") {
            query(PAYMENTS).fetch_all(&mut *tx).await?
        } else {
            vec![]
        };
        if payments.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        let offers = if projection == "full" {
            pipeline::Inputs::read(&mut tx, &start, &end, gross).await?
        } else {
            pipeline::Inputs::default()
        };
        tx.commit().await?;
        tokio::task::spawn_blocking(move || {
            project(args, name, zone, gross, (claims, anchors), payments, offers)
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
    (claims, anchors): (Vec<PgRow>, super::staff::Anchors),
    payments: Vec<PgRow>,
    offers: pipeline::Inputs,
) -> Result<Vec<u8>, ReadError> {
    let (from, until, projection, probability) = args.period();
    let browser = projection.starts_with("browser_");
    let start = from.parse::<Date>().map_err(|_| ReadError::Invalid)?;
    let end = until.parse::<Date>().map_err(|_| ReadError::Invalid)?;
    let mut totals = BTreeMap::<(Date, String), Month>::new();
    let mut currencies = BTreeSet::<String>::new();
    let mut courses = HashSet::new();
    let mut assignments = 0;
    for row in claims {
        let internal: bool = row.try_get("company_internal")?;
        let job: String = row.try_get("job_id")?;
        let claim: &str = row.try_get("claim_id")?;
        let anchor = internal && anchors.get(&job).is_some_and(|(_, first)| first == claim);
        let day = local(row.try_get("starts_at")?, &zone)?;
        if day < start {
            continue;
        }
        let run: Option<String> = row.try_get("course_run_id")?;
        courses.insert((run.is_some(), run.unwrap_or(job)));
        assignments += 1;
        let currency: String = row.try_get("currency")?;
        let m = totals.entry((day.first_of_month(), currency)).or_default();
        let cost = cents(
            row.try_get::<Option<&str>, _>("revised_total")?
                .unwrap_or(row.try_get("total_amount")?),
        )?;
        add(&mut m.cost, cost)?;
        m.confirmed += 1;
        m.internal += usize::from(internal);
        if gross {
            let mut price = row.try_get::<Option<&str>, _>("gross_total_amount")?;
            if anchor && price.is_none() {
                price = row.try_get("internal_amount")?;
            }
            if let Some(price) = price {
                add(&mut m.gross, cents(price)?)?;
                add(&mut m.priced, cost)?;
            } else {
                m.unpriced += usize::from(anchor);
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
            let (cost, revenue, margin) = m.pipeline.weighted(probability)?;
            let mut row = json!({
                "month": day.to_string(),
                "currency": currency,
                "confirmed_count": m.confirmed,
                "internal_count": m.internal,
                "unpriced_internal_count": gross.then_some(m.unpriced),
                "unknown_gross_claims": gross.then_some(m.unknown),
                "accepted_lecturer_cost": number(m.cost)?,
                "accepted_gross_known": gross.then_some(number(m.gross)?),
                "accepted_margin_known": (gross && !browser).then_some(number(m.gross - m.priced)?),
                "pipeline_cost_unknown_positions": m.pipeline.unknown_cost,
                "pipeline_lecturer_cost_known": cost.map(number).transpose()?,
                "pipeline_gross_known": gross.then_some(number(revenue)?),
                "pipeline_margin_known": gross.then_some(number(margin)?),
                "pipeline_margin_unknown_positions": gross.then_some(m.pipeline.unknown_margin),
                "lecturer_invoice_payments": number(m.paid)?
            });
            if browser {
                row["priced_lecturer_cost"] = json!(gross.then_some(number(m.priced)?));
            }
            rows.push(row);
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

#[cfg(test)]
mod tests {
    use super::*;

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
