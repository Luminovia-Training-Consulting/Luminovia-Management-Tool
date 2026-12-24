//! One authorized snapshot serves both the detailed and compact earnings API.
mod dao;
use super::{
    InvoiceRepository, InvoiceSession, MAX_INVOICES, MAX_PAYMENTS, ReadError, invoice_cents,
    parse_uuid_bytes,
    records::{instant, parse_rfc3339},
};
use jiff::Timestamp;
use luminovia_domain::dashboard::money;
use serde::Deserialize;
use serde_json::json;
use sqlx::{Row, postgres::PgRow};
use std::collections::HashMap;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "FinanceEarningsSnapshotInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Args {
    p_all: Option<bool>,
    p_claim_id: Option<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "FinanceEarningsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Rows {
    p_all: Option<bool>,
}
pub struct EarningsRequest {
    all: bool,
    claim: Option<String>,
    compact: bool,
}
impl EarningsRequest {
    /// Same detailed records and actor scope as the snapshot, but the
    /// original table endpoint accepts only the p_all parameter.
    pub fn rows(body: &[u8]) -> Option<Self> {
        let body = if body.is_empty() {
            b"{}".as_slice()
        } else {
            body
        };
        let args: Rows = super::arguments(body)?;
        Some(Self {
            all: args.p_all.unwrap_or(false),
            claim: None,
            compact: false,
        })
    }

    pub fn parse(body: &[u8], compact: bool) -> Option<Self> {
        let body = if body.is_empty() {
            b"{}".as_slice()
        } else {
            body
        };
        let args: Args = super::arguments(body)?;
        if compact
            && serde_json::from_slice::<serde_json::Value>(body)
                .ok()?
                .get("p_claim_id")
                .is_some()
        {
            return None;
        }
        if let Some(id) = &args.p_claim_id {
            parse_uuid_bytes(id).ok()?;
        }
        Some(Self {
            all: args.p_all.unwrap_or(false),
            claim: args.p_claim_id,
            compact,
        })
    }
}

pub(super) use dao::allowed;
type Slot = (String, String, String, Option<String>);

impl InvoiceRepository {
    pub async fn earnings(
        &self,
        session: InvoiceSession,
        req: EarningsRequest,
    ) -> Result<Vec<u8>, ReadError> {
        let path = if req.compact {
            "/rpc/finance_earnings_export"
        } else {
            "/rpc/finance_earnings_snapshot"
        };
        let tx = self.scoped(&session, req.all, path).await?;
        let output = if req.compact {
            Output::Export
        } else {
            Output::Detail
        };
        read(
            tx,
            (!req.all).then(|| session.actor.to_string()),
            req.claim,
            output,
        )
        .await
    }
}
pub(super) enum Output {
    Detail,
    Export,
    Dashboard { inputs: bool },
}
pub(super) async fn read(
    mut tx: sqlx::Transaction<'static, sqlx::Postgres>,
    owner: Option<String>,
    claim: Option<String>,
    output: Output,
) -> Result<Vec<u8>, ReadError> {
    let now = Timestamp::from_nanosecond(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| ReadError::Unavailable)?
            .as_nanos() as i128,
    )
    .map_err(|_| ReadError::Unavailable)?;

    let permitted = dao::permitted(&mut tx).await?;
    if !permitted {
        return Err(ReadError::Denied);
    }
    super::context_dao::utc(&mut tx).await?;
    let heads = dao::versions(&mut tx, owner, claim).await?;
    if heads.len() > MAX_INVOICES {
        return Err(ReadError::TooLarge);
    }
    let (keys, versions): (Vec<_>, Vec<_>) = heads.into_iter().unzip();
    let mut latest = HashMap::new();
    dao::visit_reviews(&mut tx, &keys, |row| {
        let id: String = row.try_get(0)?;
        let candidate = (
            super::period::stamp(row.try_get(1)?)?,
            row.try_get::<String, _>(2)?,
        );
        let head = latest.entry(id).or_insert_with(|| candidate.clone());
        if candidate > *head {
            *head = candidate;
        }
        Ok(())
    })
    .await?;
    let reviews: Vec<_> = keys
        .iter()
        .map(|k| latest.remove(k).map(|(_, id)| id))
        .collect();
    let rows = dao::claims(&mut tx, &keys, versions, MAX_INVOICES as i64 + 1, reviews).await?;
    if rows.len() > MAX_INVOICES {
        return Err(ReadError::TooLarge);
    }
    if rows.len() != keys.len() {
        return Err(ReadError::Invalid);
    }
    if rows.is_empty() {
        tx.commit().await?;
        return render(rows, vec![], vec![], output, now);
    }
    let ids = rows
        .iter()
        .map(|row| row.try_get::<&str, _>("claim_id"))
        .collect::<Result<Vec<_>, _>>()?;
    let slots: Vec<Slot> = dao::slots(&mut tx, &ids, MAX_PAYMENTS as i64 + 1).await?;
    if slots.len() > MAX_PAYMENTS {
        return Err(ReadError::TooLarge);
    }
    let plan: Vec<String> = dao::plan(&mut tx, &ids, MAX_PAYMENTS as i64 + 1).await?;
    if plan.len() > MAX_PAYMENTS {
        return Err(ReadError::TooLarge);
    }
    tx.commit().await?;
    tokio::task::spawn_blocking(move || render(rows, slots, plan, output, now))
        .await
        .map_err(|_| ReadError::Unavailable)?
}

#[derive(Default)]
struct Schedule {
    planned: usize,
    count: usize,
    released: bool,
    first: Option<String>,
    last: Option<String>,
}
impl Schedule {
    fn add(&mut self, start: &str, end: &str, released: bool) -> Result<(), ReadError> {
        let start = instant(start)?;
        let end = instant(end)?;
        self.count += 1;
        self.released |= released;
        if self.first.as_ref().is_none_or(|v| v > &start) {
            self.first = Some(start)
        }
        if self.last.as_ref().is_none_or(|v| v < &end) {
            self.last = Some(end)
        }
        Ok(())
    }
    fn reason(&self, cancelled: bool) -> Option<&'static str> {
        if cancelled {
            Some("cancelled")
        } else if self.count == 0 || self.count != self.planned {
            Some("schedule_mismatch")
        } else if self.released {
            Some("partial_delivery")
        } else {
            None
        }
    }
    fn stage(
        &self,
        review: Option<&str>,
        invoice: Option<&str>,
        special: bool,
        now: Timestamp,
    ) -> &'static str {
        match (review, invoice) {
            (Some("cancelled"), _) if !special => "review",
            (_, Some("paid")) => "paid",
            (_, Some(_)) => "invoiced",
            (Some(_), _) => "review",
            _ if self.last.as_deref().is_some_and(|s| {
                s == "-infinity" || parse_rfc3339(s).is_some_and(|end| end <= now)
            }) =>
            {
                "completed"
            }
            _ => "expected",
        }
    }
}

fn numeric(token: &str) -> Result<serde_json::Number, ReadError> {
    let cents = invoice_cents(token)
        .and_then(|n| i64::try_from(n).ok())
        .ok_or(ReadError::Invalid)?;
    money(cents).map_err(|_| ReadError::Invalid)
}

fn render(
    rows: Vec<PgRow>,
    slots: Vec<Slot>,
    plan: Vec<String>,
    mode: Output,
    now: Timestamp,
) -> Result<Vec<u8>, ReadError> {
    let mut schedules = HashMap::<String, Schedule>::new();
    for id in plan {
        schedules.entry(id).or_default().planned += 1;
    }
    for (id, start, end, released) in slots {
        schedules
            .entry(id)
            .or_default()
            .add(&start, &end, released.is_some())?;
    }
    let mut dashboard = Vec::new();
    let mut output = Vec::new();
    for row in rows {
        let text = |key: &str| row.try_get::<&str, _>(key);
        let maybe = |key: &str| row.try_get::<Option<&str>, _>(key);
        let id = text("claim_id")?;
        let schedule = schedules.remove(id).unwrap_or_default();
        let cancelled = text("status")? == "cancelled";
        let reason = schedule.reason(cancelled);
        let series = maybe("series_approval_id")?.is_some();
        let exceptional = maybe("exception_approval_id")?.is_some();
        let stage = schedule.stage(reason, maybe("invoice_status")?, series || exceptional, now);
        let internal = row.try_get::<bool, _>("company_internal")?;
        // Internal planning fees never open a billing workflow.
        if internal
            && (matches!(mode, Output::Detail)
                || maybe("internal_fee")?.is_none_or(|v| invoice_cents(v) == Some(0)))
        {
            continue;
        }
        let total = if internal {
            maybe("internal_fee")?.unwrap_or("0")
        } else if series {
            text("gross_amount")?
        } else if exceptional {
            text("invoice_total")?
        } else {
            maybe("revised_total")?.unwrap_or(text("total_amount")?)
        };
        if matches!(mode, Output::Dashboard { .. }) {
            let amount = if stage == "review" {
                0
            } else {
                super::records::cents(total)?
            };
            dashboard.push(
                luminovia_domain::dashboard::Row::lecturer(text("currency")?.to_owned(), amount)
                    .map_err(|_| ReadError::Invalid)?,
            );
            continue;
        }
        let value = numeric(total)?;
        let mut item = json!({
            "title":text("title")?,
            "lecturer_name":text("lecturer_name")?,
            "customer_name":maybe("customer_name")?.unwrap_or_default(),
            "starts_at":schedule.first,
            "total_amount":total,
            "currency":text("currency")?,
            "stage":stage
        });
        if matches!(mode, Output::Detail) {
            item["claim_id"] = json!(id);
            item["job_id"] = json!(text("job_id")?);
            item["lecturer_id"] = json!(text("lecturer_id")?);
            item["ends_at"] = json!(schedule.last);
            item["amount"] = json!(numeric(
                maybe("revised_amount")?.unwrap_or(text("amount")?)
            )?);
            item["rate_unit"] = json!(maybe("revised_unit")?.unwrap_or(text("rate_unit")?));
            item["total_amount"] = value.into();
            item["invoice_id"] = json!(maybe("invoice_id")?);
            item["invoice_eligible_at"] = json!(schedule.last.filter(|_| reason.is_none()));
            item["invoice_review_required"] = json!(reason.is_some());
            item["invoice_review_reason"] = json!(reason);
            item["invoice_review_status"] = json!(maybe("review_status")?);
            item["invoice_review_note"] = json!(maybe("resolution_note")?);
        }
        output.push(item);
    }
    if let Output::Dashboard { inputs } = mode {
        return luminovia_domain::dashboard::project(dashboard, inputs, true)
            .map_err(|_| ReadError::Invalid);
    }
    serde_json::to_vec(&output).map_err(|_| ReadError::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordered_boundaries_and_last_instant() {
        let mut s = Schedule {
            planned: 2,
            ..Default::default()
        };
        assert_eq!(s.reason(false), Some("schedule_mismatch"));
        s.add(
            "2027-01-03 08:00:00+00",
            "2027-01-03 13:00:00.000001+00",
            false,
        )
        .unwrap();
        s.add("2027-01-01 08:00:00+00", "2027-01-01 13:00:00+00", false)
            .unwrap();
        assert_eq!(s.first.as_deref(), Some("2027-01-01T08:00:00+00:00"));
        assert_eq!(s.reason(false), None);
        let end = parse_rfc3339(s.last.as_deref().unwrap()).unwrap();
        assert_eq!(
            s.stage(
                None,
                None,
                false,
                end.checked_sub(jiff::SignedDuration::from_micros(1))
                    .unwrap(),
            ),
            "expected"
        );
        assert_eq!(s.stage(None, None, false, end), "completed");
        s.released = true;
        assert_eq!(s.reason(false), Some("partial_delivery"));
        assert_eq!(s.reason(true), Some("cancelled"));
    }
    #[test]
    fn ordinary_cancellation_requires_review_even_after_payment() {
        let s = Schedule::default();
        let now = Timestamp::UNIX_EPOCH;
        assert_eq!(
            s.stage(Some("cancelled"), Some("paid"), false, now),
            "review"
        );
        assert_eq!(s.stage(Some("cancelled"), Some("paid"), true, now), "paid");
        assert_eq!(
            s.stage(Some("partial_delivery"), Some("approved"), false, now),
            "invoiced"
        );
        assert_eq!(
            s.stage(Some("schedule_mismatch"), None, false, now),
            "review"
        );
    }
    #[test]
    fn reject_invalid_scope_and_fractional_cents() {
        assert!(EarningsRequest::parse(br#"{"p_claim_id":null}"#, true).is_none());
        assert!(EarningsRequest::parse(br#"{"p_lecturer_id":"other"}"#, false).is_none());
        assert!(numeric("5500.001").is_err());
        assert_eq!(numeric("0.00").unwrap().as_f64(), Some(0.0));
    }
}
