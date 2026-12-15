//! Gross reports use stored agreement snapshots for accepted claims.
//! Only open daily offers need their current schedule resolved.
use super::{
    InvoiceRepository, InvoiceSession, MAX_INVOICES, MAX_PAYMENTS, ReadError, parse_uuid_bytes,
    records::{cents, instant},
};
use crate::{
    dashboard::money,
    platform_split::{Budget, RateUnit, Schedule, Split},
    teaching_price::Session,
};
use jiff::{Timestamp, tz::TimeZone};
use serde::Deserialize;
use serde_json::{Number, json};
use sqlx::{Row, postgres::PgRow};
use std::collections::HashMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    p_job_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    p_organisation_id: Option<String>,
}
pub struct CommissionRequest {
    job: Option<String>,
    organisation: Option<String>,
}
impl CommissionRequest {
    pub fn parse(body: &[u8], exact: bool) -> Option<Self> {
        let (job, organisation) = if exact {
            (Some(super::arguments::<Job>(body)?.p_job_id), None)
        } else {
            (None, super::arguments::<Report>(body)?.p_organisation_id)
        };
        if let Some(id) = job.as_ref().or(organisation.as_ref()) {
            parse_uuid_bytes(id).ok()?;
        }
        Some(Self { job, organisation })
    }
}
pub(super) const VERSIONS:&str="select claim_id::text,version,financial from private.commission_versions
where ($1::text::uuid is null or job_id=$1::text::uuid) and ($2::text::uuid is null or organisation_id=$2::text::uuid
 or (organisation_id is null and run_organisation_id=$2::text::uuid))
";
pub(super) const INPUTS: &str = "
select job_id::text,title,status::text,capacity,time_zone,rate_unit::text,
       job_currency,job_rate::text,job_total::text,offer_id::text,
       organisation_id::text,organisation_name,offer_currency,offer_rate::text,offer_total::text,
       offer_percent::text,offer_platform::text,offer_net::text,offer_net_total::text,daily::text,
       claim_id::text,claim_currency,claim_rate::text,claim_total::text,lecturer_id::text,
       lecturer_name,accepted_at::text,ledger_currency,ledger_rate::text,ledger_total::text,
       ledger_percent::text,ledger_platform::text,ledger_net::text,ledger_net_total::text,
       revised_rate,revised_total,revised_percent::text,revised_platform::text,
       revised_net::text,revised_net_total::text,run_organisation_id::text,
       job_customer_name,claim_lecturer_id::text,claimed_at::text
from private.commission_base c
left join unnest($4::text[]::uuid[],$5::integer[],$6::integer[]) picked(k,rev,price) on picked.k=c.claim_id
left join private.commission_terms t on t.amended_claim=c.claim_id and t.version=picked.rev
left join private.commission_prices p on p.priced_claim=c.claim_id and p.version=picked.price
where ($1::text::uuid is null or job_id=$1::text::uuid) and ($2::text::uuid is null or organisation_id=$2::text::uuid
 or (organisation_id is null and run_organisation_id=$2::text::uuid))
and (c.claim_id is null or picked.k is not null)
and (picked.rev is null or t.version is not null) and (picked.price is null or p.version is not null)
order by job_id,claim_id limit $3";

// A later change may update only the lecturer agreement. Keep the last
// financial revision separately so that the platform amount is retained.
#[derive(Default)]
pub(super) struct Selected {
    pub ids: Vec<String>,
    terms: Vec<Option<i32>>,
    pub prices: Vec<Option<i32>>,
}
pub(super) async fn select_versions(
    db: &mut sqlx::PgConnection,
    job: Option<&str>,
    organisation: Option<&str>,
    limit: usize,
) -> Result<Selected, ReadError> {
    let mut rows = sqlx::query_as::<_, (String, Option<i32>, bool)>(VERSIONS)
        .bind(job)
        .bind(organisation)
        .fetch(db);
    let mut latest = HashMap::<String, (Option<i32>, Option<i32>)>::new();
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (id, version, financial) = row?;
        let head = latest.entry(id).or_default();
        head.0 = head.0.max(version);
        if financial {
            head.1 = head.1.max(version);
        }
        if latest.len() > limit {
            return Err(ReadError::TooLarge);
        }
    }
    let mut picked = Selected::default();
    for (id, (terms, price)) in latest {
        picked.ids.push(id);
        picked.terms.push(terms);
        picked.prices.push(price);
    }
    Ok(picked)
}
const SLOTS: &str =
    "select job_id::text,starts_at::text,ends_at::text from private.commission_slot_inputs
where job_id=any($1::text[]::uuid[]) order by job_id,starts_at,id limit $2";

fn open_daily(row: &PgRow) -> Result<bool, ReadError> {
    Ok(row.try_get::<Option<&str>, _>("daily")?.is_some()
        && row.try_get::<Option<&str>, _>("claim_id")?.is_none())
}
impl InvoiceRepository {
    pub async fn commission(
        &self,
        session: InvoiceSession,
        req: CommissionRequest,
    ) -> Result<Vec<u8>, ReadError> {
        let path = if req.job.is_some() {
            "/rpc/job_commission_report"
        } else {
            "/rpc/commission_report_snapshot"
        };
        let mut tx = self.scoped(&session, false, path).await?;
        let permitted: Option<bool> =
            sqlx::query_scalar("select exists(select from private.reader_grants where permission='finance.gross.read')")
                .fetch_one(&mut *tx)
                .await?;
        if permitted != Some(true) {
            return Err(ReadError::Denied);
        }
        sqlx::query("set local time zone 'UTC'")
            .execute(&mut *tx)
            .await?;
        let selected = select_versions(
            &mut tx,
            req.job.as_deref(),
            req.organisation.as_deref(),
            MAX_INVOICES,
        )
        .await?;
        let rows = sqlx::query(INPUTS)
            .bind(req.job)
            .bind(req.organisation)
            .bind(MAX_INVOICES as i64 + 1)
            .bind(&selected.ids)
            .bind(selected.terms)
            .bind(selected.prices)
            .fetch_all(&mut *tx)
            .await?;
        if rows.len() > MAX_INVOICES {
            return Err(ReadError::TooLarge);
        }
        let mut ids = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for row in &rows {
            if let Some(id) = row.try_get::<Option<&str>, _>("claim_id")?
                && !seen.insert(id)
            {
                return Err(ReadError::Invalid);
            }
            if open_daily(row)? {
                ids.push(row.try_get::<&str, _>("job_id")?);
            }
        }
        if seen.len() != selected.ids.len() {
            return Err(ReadError::Invalid);
        }
        let slots = if ids.is_empty() {
            vec![]
        } else {
            sqlx::query_as(SLOTS)
                .bind(ids)
                .bind(MAX_PAYMENTS as i64 + 1)
                .fetch_all(&mut *tx)
                .await?
        };
        if slots.len() > MAX_PAYMENTS {
            return Err(ReadError::TooLarge);
        }
        tx.commit().await?;
        tokio::task::spawn_blocking(move || render(rows, slots))
            .await
            .map_err(|_| ReadError::Unavailable)?
    }
}

fn local_day(date: jiff::civil::Date) -> Result<i64, ReadError> {
    let month = time::Month::try_from(date.month() as u8).map_err(|_| ReadError::Invalid)?;
    let day = time::Date::from_calendar_date(i32::from(date.year()), month, date.day() as u8)
        .map_err(|_| ReadError::Invalid)?;
    Ok(i64::from(day.to_julian_day()))
}
fn session(zone: &TimeZone, start: &str, end: &str) -> Result<Session, ReadError> {
    let parse = |s: &str| {
        instant(s)?
            .parse::<Timestamp>()
            .map_err(|_| ReadError::Invalid)
    };
    let start = parse(start)?;
    let end = parse(end)?;
    window(zone, start, end)
}
pub(super) fn window(
    zone: &TimeZone,
    start: Timestamp,
    end: Timestamp,
) -> Result<Session, ReadError> {
    let (first, last) = super::period::teaching_dates(zone, start, end)?;
    Ok(Session {
        start_micros: start.as_microsecond(),
        end_micros: end.as_microsecond(),
        first_day: local_day(first)?,
        last_day: local_day(last)?,
    })
}
pub(super) fn daily(row: &PgRow, slots: &[(String, String)]) -> Result<Option<Split>, ReadError> {
    let budget = Budget {
        rate: cents(row.try_get("offer_rate")?)?,
        total: cents(row.try_get("offer_total")?)?,
    };
    let daily = cents(row.try_get("daily")?)?;
    daily_split(row, slots, budget, daily)
}
pub(super) fn daily_split(
    row: &PgRow,
    slots: &[(String, String)],
    budget: Budget,
    daily: i64,
) -> Result<Option<Split>, ReadError> {
    if slots.is_empty() {
        return Ok(None);
    }
    let zone = TimeZone::get(row.try_get("time_zone")?).map_err(|_| ReadError::Invalid)?;
    let sessions = slots
        .iter()
        .map(|(start, end)| session(&zone, start, end))
        .collect::<Result<Vec<_>, _>>()?;
    let schedule = Schedule::from_sessions(&sessions).map_err(|_| ReadError::Invalid)?;
    let Some(unit) = RateUnit::from_code(row.try_get("rate_unit")?) else {
        return Ok(None);
    };
    if i128::from(daily) * i128::from(schedule.teaching_days) > i128::from(budget.total) {
        return Ok(None);
    }
    budget
        .daily(daily, unit, schedule)
        .map(Some)
        .map_err(|_| ReadError::Invalid)
}

fn number(value: Option<i64>) -> Result<Option<Number>, ReadError> {
    value.map(money).transpose().map_err(|_| ReadError::Invalid)
}
fn render(rows: Vec<PgRow>, slots: Vec<(String, String, String)>) -> Result<Vec<u8>, ReadError> {
    let mut schedules = HashMap::<String, Vec<_>>::new();
    for (job, start, end) in slots {
        schedules.entry(job).or_default().push((start, end));
    }
    let mut output = Vec::with_capacity(rows.len());
    for row in rows {
        let required = |key: &str| row.try_get::<&str, _>(key);
        let text = |key: &str| row.try_get::<Option<&str>, _>(key);
        // A live offer can change after acceptance. Only a locked ledger or
        // amendment can price a confirmed assignment, even on legacy imports.
        let assigned = text("claim_id")?.is_some();
        let first = |keys: &[&str]| -> Result<Option<i64>, ReadError> {
            for key in keys {
                if assigned && key.starts_with("offer_") {
                    continue;
                }
                if let Some(value) = text(key)? {
                    return cents(value).map(Some);
                }
            }
            Ok(None)
        };
        let id = required("job_id")?;
        let commissioned = if assigned {
            text("ledger_currency")?.is_some()
        } else {
            text("offer_id")?.is_some()
        };
        let currency = if commissioned {
            text("ledger_currency")?.or(text("offer_currency")?)
        } else {
            text("claim_currency")?.or(text("job_currency")?)
        };
        let (percent, platform, rate, total) = if open_daily(&row)? {
            let slots = schedules.remove(id).unwrap_or_default();
            let split = daily(&row, &slots)?;
            (
                split.map(|s| i64::from(s.platform_basis_points)),
                split.map(|s| s.platform_total),
                split.map(|s| s.lecturer.rate),
                split.map(|s| s.lecturer.total),
            )
        } else {
            (
                first(&["revised_percent", "ledger_percent", "offer_percent"])?,
                first(&["revised_platform", "ledger_platform", "offer_platform"])?,
                first(&[
                    "revised_net",
                    "revised_rate",
                    "ledger_net",
                    "offer_net",
                    "claim_rate",
                    "job_rate",
                ])?,
                first(&[
                    "revised_net_total",
                    "revised_total",
                    "ledger_net_total",
                    "offer_net_total",
                    "claim_total",
                    "job_total",
                ])?,
            )
        };
        output.push(json!({
            "job_id":id,
            "claim_id":text("claim_id")?,
            "organisation_id":text("organisation_id")?.or(text("run_organisation_id")?),
            "organisation_name":text("organisation_name")?.or(text("job_customer_name")?),
            "title":required("title")?,
            "status":required("status")?,
            "currency":currency,
            "gross_amount":number(first(&["ledger_rate","offer_rate"])?)?,
            "gross_total_amount":number(first(&["ledger_total","offer_total"])?)?,
            "platform_percent":number(percent)?,
            "platform_total_amount":number(platform)?,
            "lecturer_net_amount":number(rate)?,
            "lecturer_net_total_amount":number(total)?,
            "lecturer_id":text("lecturer_id")?.or(text("claim_lecturer_id")?),
            "lecturer_name":text("lecturer_name")?,
            "accepted_at":text("accepted_at")?.or(text("claimed_at")?).map(instant).transpose()?,
            "pricing_model":if commissioned{"commission"}else{"legacy_net"},
            "capacity":row.try_get::<i32,_>("capacity")?
        }));
    }
    serde_json::to_vec(&output).map_err(|_| ReadError::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn occupied_dates_use_local_midnight_with_exclusive_end() {
        let zone = TimeZone::get("Europe/Berlin").unwrap();
        let start = "2027-07-01 21:00:00+00";
        let slot = session(&zone, start, "2027-07-01 22:00:00+00").unwrap();
        assert_eq!(slot.first_day, slot.last_day);
        let later = session(&zone, start, "2027-07-01 22:00:00.000001+00").unwrap();
        assert_eq!(later.first_day + 1, later.last_day);
    }
    #[test]
    fn spring_forward_and_fall_back_use_elapsed_time() {
        let zone = TimeZone::get("Europe/Berlin").unwrap();
        for (start, end, hours) in [
            ("2027-03-27 23:00:00+00", "2027-03-28 22:00:00+00", 23),
            ("2027-10-30 22:00:00+00", "2027-10-31 23:00:00+00", 25),
        ] {
            let s = Schedule::from_sessions(&[session(&zone, start, end).unwrap()]).unwrap();
            assert_eq!(s.teaching_days, 1);
            assert_eq!(s.elapsed_micros, hours * 3600000000);
        }
    }
    #[test]
    fn job_filter_cannot_be_omitted_or_repurposed_as_organisation() {
        assert!(CommissionRequest::parse(b"{}", true).is_none());
        assert!(
            CommissionRequest::parse(
                br#"{"p_job_id":"11111111-1111-4111-8111-111111111111"}"#,
                false
            )
            .is_none()
        );
        assert!(CommissionRequest::parse(br#"{"p_organisation_id":null}"#, false).is_some());
    }
}
