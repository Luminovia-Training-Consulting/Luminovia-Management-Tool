//! Internal lecturer reports. All reads use one MFA and edition-checked snapshot.
mod report;
mod wire_read_dao;
use super::revenue::{Anchors, internal_revenue};
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, parse_uuid_bytes,
    period::{bounded, date, midnight, stamp},
};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::Deserialize;
use serde_json::json;
use sqlx::postgres::PgRow;
pub(super) use wire_read_dao::allowed;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "StaffLecturerFinanceAccountsInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    p_search: Option<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "StaffLecturerFinancePeriodInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Period {
    p_lecturer_id: String,
    p_from: String,
    p_until: String,
    p_after_at: Option<String>,
    p_after_claim_id: Option<String>,
}
type Cursor = (Timestamp, String);
enum Request {
    Accounts(String),
    Details {
        lecturer: String,
        from: Date,
        through: Date,
        assignments: bool,
        cursor: Option<Cursor>,
    },
}
pub struct StaffRequest(Request);
impl StaffRequest {
    pub fn parse(body: &[u8], accounts: bool, assignments: bool) -> Option<Self> {
        if accounts {
            let body = if body.is_empty() {
                b"{}".as_slice()
            } else {
                body
            };
            let s = super::arguments::<Search>(body)?
                .p_search
                .unwrap_or_default();
            let term = s.trim_matches(' ').to_lowercase();
            return (term.chars().count() <= 100).then_some(Self(Request::Accounts(term)));
        }
        let p = super::arguments::<Period>(body)?;
        parse_uuid_bytes(&p.p_lecturer_id).ok()?;
        let from = date(&p.p_from)?;
        let through = date(&p.p_until)?;
        if through < from || from.duration_until(through).as_secs() > 730 * 86400 {
            return None;
        }
        let cursor = match (p.p_after_at, p.p_after_claim_id) {
            (None, None) => None,
            (Some(at), Some(id)) if assignments => {
                parse_uuid_bytes(&id).ok()?;
                Some((at.parse().ok()?, id.to_ascii_lowercase()))
            }
            _ => return None,
        };
        Some(Self(Request::Details {
            lecturer: p.p_lecturer_id.to_ascii_lowercase(),
            from,
            through,
            assignments,
            cursor,
        }))
    }
}
type Entry = (String, String, String, String);
#[derive(Default)]
struct Bills {
    invoices: Vec<Entry>,
    payments: Vec<Entry>,
    repayments: Vec<(String, String, String)>,
}
struct Snapshot {
    from: Date,
    through: Date,
    zone: TimeZone,
    zone_name: String,
    begin: Timestamp,
    end: Timestamp,
    now: Timestamp,
    lecturer: String,
    name: String,
    gross: bool,
    assignments: bool,
    cursor: Option<Cursor>,
    schedule: report::Schedule,
    starts: std::collections::HashMap<String, Timestamp>,
    claims: Vec<PgRow>,
    anchors: Anchors,
    bills: Bills,
}
impl InvoiceRepository {
    pub async fn staff(
        &self,
        session: InvoiceSession,
        request: StaffRequest,
    ) -> Result<Vec<u8>, ReadError> {
        let path = match &request.0 {
            Request::Accounts(_) => "/rpc/staff_lecturer_finance_accounts",
            Request::Details {
                assignments: true, ..
            } => "/rpc/staff_lecturer_finance_assignments",
            _ => "/rpc/staff_lecturer_finance_report",
        };
        let mut tx = self.scoped(&session, true, path).await?;
        let (zone_name, gross): (String, bool) = wire_read_dao::reader(&mut tx)
            .await?
            .ok_or(ReadError::Denied)?;

        let (lecturer, from, through, assignments, cursor) = match request.0 {
            Request::Accounts(term) => {
                let names: Vec<(String, String)> = bounded(
                    crate::invoice_repository::projection_dao::staff_finance_subjects_bounded()
                        .record_all(&mut tx)
                        .await?,
                )?;
                tx.commit().await?;
                return tokio::task::spawn_blocking(move || {
                    let mut names: Vec<_> = names
                        .into_iter()
                        .map(|(id, name)| (name.to_lowercase(), name, id))
                        .filter(|(lower, _, _)| lower.contains(&term))
                        .collect();
                    names.sort_unstable();
                    let output: Vec<_> = names
                        .into_iter()
                        .take(50)
                        .map(|(_, name, id)| json!({"id":id,"display_name":name}))
                        .collect();
                    serde_json::to_vec(&output).map_err(|_| ReadError::Invalid)
                })
                .await
                .map_err(|_| ReadError::Unavailable)?;
            }
            Request::Details {
                lecturer,
                from,
                through,
                assignments,
                cursor,
            } => (lecturer, from, through, assignments, cursor),
        };
        let name =
            crate::invoice_repository::projection_dao::staff_finance_subjects_for_id(&lecturer)
                .scalar_optional(&mut tx)
                .await?
                .ok_or(ReadError::BadRequest)?;
        let zone = TimeZone::get(&zone_name).map_err(|_| ReadError::Invalid)?;
        let begin = midnight(from, &zone)?;
        let end = midnight(through.tomorrow().map_err(|_| ReadError::Invalid)?, &zone)?;
        if cursor
            .as_ref()
            .is_some_and(|(t, _)| *t < begin || *t >= end)
        {
            return Err(ReadError::BadRequest);
        }
        let now = Timestamp::now();
        let sessions = bounded(wire_read_dao::sessions(&mut tx, &lecturer, begin, end).await?)?;
        let after = cursor.clone();
        let mut schedule = tokio::task::spawn_blocking(move || {
            report::Schedule::select(sessions, begin, end, assignments, after)
        })
        .await
        .map_err(|_| ReadError::Unavailable)??;
        let ids = schedule.ids();
        // A course may have later sessions outside the report period.
        // They affect lifecycle status, never billed time or period totals.
        if assignments && !ids.is_empty() {
            wire_read_dao::extend_sessions(&mut tx, &lecturer, &ids, end, &mut schedule).await?;
        }
        use super::forecast::dao::{Sessions, starts};
        let starts = starts(&mut tx, Sessions::Claims(&ids)).await?;
        let expected = ids.len();
        let claims = if ids.is_empty() {
            vec![]
        } else {
            use wire_read_dao::{Revision, revisions};
            let versions = revisions(&mut tx, Revision::Fee, &ids, &lecturer).await?;
            let mut prices = if gross {
                revisions(&mut tx, Revision::Platform, &ids, &lecturer).await?
            } else {
                Default::default()
            };
            let picks = versions
                .into_iter()
                .map(|(key, revision)| {
                    let price = prices.remove(&key).flatten();
                    (key, revision, price)
                })
                .collect();
            if !prices.is_empty() {
                return Err(ReadError::Invalid);
            }
            bounded(wire_read_dao::claims(&mut tx, &lecturer, picks).await?)?
        };
        if claims.len() != expected {
            return Err(ReadError::Invalid);
        }
        super::revenue::validate_claims(&claims)?;
        let anchors = if gross {
            Anchors::load(&mut tx, &claims).await?
        } else {
            Anchors::default()
        };
        let mut bills = Bills::default();
        if !assignments {
            bills.invoices =
                bounded(wire_read_dao::invoices(&mut tx, &lecturer, from, through).await?)?;
            let invoice_ids = bills.invoices.iter().map(|(id, ..)| id.clone()).collect();
            bills.payments = bounded(
                wire_read_dao::payments(&mut tx, &lecturer, now, invoice_ids, begin, end).await?,
            )?;
            bills.repayments =
                bounded(wire_read_dao::repayments(&mut tx, &lecturer, from, through).await?)?;
        }
        tx.commit().await?;
        let data = Snapshot {
            from,
            through,
            zone,
            zone_name,
            begin,
            end,
            now,
            lecturer,
            name,
            gross,
            assignments,
            cursor,
            schedule,
            starts,
            claims,
            anchors,
            bills,
        };
        tokio::task::spawn_blocking(move || report::render(data))
            .await
            .map_err(|_| ReadError::Unavailable)?
    }
}
