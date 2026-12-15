//! Internal lecturer reports. All reads use one MFA and edition-checked snapshot.
mod report;
use super::revenue::{Anchors, internal_revenue};
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, parse_uuid_bytes,
    period::{bounded, date, midnight, stamp},
};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::Deserialize;
use serde_json::json;
use sqlx::postgres::PgRow;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    p_search: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Period {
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
const SESSIONS: &str = "select claim_id::text,starts_at::text,ends_at::text from private.staff_finance_sessions
 where lecturer_id=$1::text::uuid and starts_at<$3::text::timestamptz and ends_at>$2::text::timestamptz limit $4";
pub(super) const VERSIONS: &str =
    "select v.claim_id::text,v.version from private.forecast_versions_v2 v
 join private.staff_finance_base_v2 c on c.claim_id=v.claim_id
 where c.claim_id=any($1::text[]::uuid[]) and c.lecturer_id=$2::text::uuid limit 50001";
pub(super) const PLATFORM_VERSIONS: &str =
    "select claim_id::text,version from private.staff_platform_versions
 where claim_id=any($1::text[]::uuid[]) and lecturer_id=$2::text::uuid limit 50001";
pub(super) const CLAIMS: &str = "select c.claim_id::text,c.job_id::text,c.company_internal,c.currency,c.total_amount::text,
 m.revised_total,c.gross_total_amount::text,c.internal_amount::text,c.title,c.visible,
 c.ledger_currency,c.platform_total_amount::text,p.platform_total_amount::text as revised_platform
 from private.staff_finance_base_v2 c
 join unnest($1::text[]::uuid[],$4::integer[],$5::integer[]) picked(id,rev,price) on picked.id=c.claim_id
 left join private.forecast_terms m on m.claim_id=c.claim_id and m.version=picked.rev
 left join private.staff_platform_terms p on p.claim_id=c.claim_id and p.version=picked.price and p.lecturer_id=c.lecturer_id
 where (picked.rev is null or m.version is not null) and (picked.price is null or p.version is not null)
 and c.lecturer_id=$2::text::uuid limit $3";
const INVOICES: &str =
    "select id::text,issued_on::text,currency,total_amount::text from private.book_invoices
 where user_id=$1::text::uuid and issued_on between $2::text::date and $3::text::date
 and status in ('submitted','approved','paid') limit $4";
const PAYMENTS: &str = "select i.id::text,p.paid_at::text,p.currency,p.amount::text from private.book_receipts p
 join private.book_invoices i on i.id=p.invoice_id and i.currency=p.currency
 where i.user_id=$1::text::uuid and p.voided_at is null and p.paid_at<=$2::text::timestamptz
 and (i.id=any($3::text[]::uuid[]) or (p.paid_at>=$4::text::timestamptz and p.paid_at<$5::text::timestamptz)) limit $6";
const REPAYMENTS: &str = "select received_on::text,currency,amount::text from private.staff_finance_repayments
 where lecturer_id=$1::text::uuid and received_on between $2::text::date and $3::text::date limit $4";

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
        let (zone_name, gross): (String, bool) = sqlx::query_as(
            "select time_zone,exists(select from private.reader_grants where permission='finance.gross.read') from private.staff_finance_reader",
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ReadError::Denied)?;
        let limit = MAX_PAYMENTS as i64 + 1;
        let (lecturer, from, through, assignments, cursor) = match request.0 {
            Request::Accounts(term) => {
                let names: Vec<(String, String)> = bounded(
                    sqlx::query_as(
                        "select id::text,display_name from private.staff_finance_subjects limit $1",
                    )
                    .bind(limit)
                    .fetch_all(&mut *tx)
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
        let name = sqlx::query_scalar(
            "select display_name from private.staff_finance_subjects where id=$1::text::uuid",
        )
        .bind(&lecturer)
        .fetch_optional(&mut *tx)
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
        let sessions: Vec<(String, String, String)> = bounded(
            sqlx::query_as(SESSIONS)
                .bind(&lecturer)
                .bind(begin.to_string())
                .bind(end.to_string())
                .bind(limit)
                .fetch_all(&mut *tx)
                .await?,
        )?;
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
            let mut rows = sqlx::query_as::<_, (String, String)>(
                "select claim_id::text,ends_at::text from private.staff_finance_sessions
                 where lecturer_id=$1::text::uuid and claim_id=any($2::text[]::uuid[])
                 and starts_at>=$3::text::timestamptz",
            )
            .bind(&lecturer)
            .bind(&ids)
            .bind(end.to_string())
            .fetch(&mut *tx);
            while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
                let (id, stop) = row?;
                schedule.extend_end(&id, stamp(&stop)?)?;
            }
        }
        let starts = super::period::earliest(
            &mut tx,
            super::revenue::STARTS,
            ids.iter().map(|id| &id[..]).collect(),
        )
        .await?;
        let expected = ids.len();
        let claims = if ids.is_empty() {
            vec![]
        } else {
            let versions = super::amendments::reduce(
                &mut tx,
                sqlx::query(VERSIONS).bind(&ids).bind(&lecturer),
                expected,
            )
            .await?;
            let mut prices = if gross {
                super::amendments::reduce(
                    &mut tx,
                    sqlx::query(PLATFORM_VERSIONS).bind(&ids).bind(&lecturer),
                    expected,
                )
                .await?
            } else {
                Default::default()
            };
            let (keys, numbers): (Vec<_>, Vec<_>) = versions.into_iter().unzip();
            let platform: Vec<_> = keys
                .iter()
                .map(|key| prices.remove(key).flatten())
                .collect();
            if !prices.is_empty() {
                return Err(ReadError::Invalid);
            }
            bounded(
                sqlx::query(CLAIMS)
                    .bind(keys)
                    .bind(&lecturer)
                    .bind(limit)
                    .bind(numbers)
                    .bind(platform)
                    .fetch_all(&mut *tx)
                    .await?,
            )?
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
            bills.invoices = bounded(
                sqlx::query_as(INVOICES)
                    .bind(&lecturer)
                    .bind(from.to_string())
                    .bind(through.to_string())
                    .bind(limit)
                    .fetch_all(&mut *tx)
                    .await?,
            )?;
            let invoice_ids: Vec<_> = bills.invoices.iter().map(|(id, ..)| id.clone()).collect();
            bills.payments = bounded(
                sqlx::query_as(PAYMENTS)
                    .bind(&lecturer)
                    .bind(now.to_string())
                    .bind(invoice_ids)
                    .bind(begin.to_string())
                    .bind(end.to_string())
                    .bind(limit)
                    .fetch_all(&mut *tx)
                    .await?,
            )?;
            bills.repayments = bounded(
                sqlx::query_as(REPAYMENTS)
                    .bind(&lecturer)
                    .bind(from.to_string())
                    .bind(through.to_string())
                    .bind(limit)
                    .fetch_all(&mut *tx)
                    .await?,
            )?;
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
